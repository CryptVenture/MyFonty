//! Kerning tables: OpenType `GPOS` (`kern` feature) and the legacy `kern` table.
//!
//! The model carries pair kerning as `(left glyph name, right glyph name, value)`. Writing every
//! pair as its own record is correct but large: a font with 1,500 pairs between ~40 glyphs is
//! hundreds of kilobytes of redundant data once accented variants share kerning rows. So the
//! pairs are compressed into **class-based `PairPos` format 2** by grouping glyphs that have
//! identical kerning rows (left side) or identical kerning columns (right side). Glyphs whose row
//! or column is unique do not class-compress, they would only inflate the class matrix, so their
//! pairs move to **`PairPos` format 1** subtables placed *before* the class subtable (a lookup
//! applies the first subtable that matches, so exact pairs override the class matrix, the
//! standard "exceptions first" layout). Pure format 1, pure classes, and the hybrid are all built
//! and the smallest wins; ties prefer classes, then hybrid, then pairs.
//!
//! * One lookup (type 2), one `kern` feature, scripts `DFLT` and `latn` (default language system).
//! * `valueFormat1 = 0x0004` (XAdvance of the first glyph only), `valueFormat2 = 0`.
//! * Subtable offsets that would exceed 16 bits switch the lookup to type 9 (Extension)
//!   automatically; format 1 subtables are split so their `PairSet` offsets always fit.
//! * Output is a pure function of the font: all grouping uses ordered maps.
//!
//! The legacy `kern` table (format 0, Windows header with a single horizontal subtable) is
//! written for TrueType flavour only and only while the pair count fits the 16-bit subtable
//! length ([`LEGACY_KERN_MAX_PAIRS`]). Modern shapers ignore it when `GPOS` has a `kern` feature.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use myfonty_model::{Error, Font, Result};

use crate::common::Flavor;

/// A format 0 `kern` subtable stores its byte length in a `uint16`: `14 + 6 * n <= 65535`.
pub const LEGACY_KERN_MAX_PAIRS: usize = 10_920;

/// Largest class matrix (bytes) the class strategies are allowed to build.
const MATRIX_CAP: usize = 8 << 20;

/// `PairPos` value format: XAdvance only.
const VALUE_FORMAT_X_ADVANCE: u16 = 0x0004;

/// `(left, right, value)`. In a static font the value is the kerning value itself; in a variable
/// font it is the 1-based id of a distinct per-master value vector (0 = zero everywhere).
type Pair = (u16, u16, i32);
/// One kerning row: `(right glyph, value)` sorted by right glyph.
type Row = Vec<(u16, i32)>;

/// `PairPos` value format: XAdvance + XAdvDevice (a `VariationIndex` into the GDEF store).
const VALUE_FORMAT_X_ADVANCE_VAR: u16 = 0x0044;
/// `VariationIndex` device table: outer, inner, deltaFormat 0x8000.
const VAR_INDEX_LEN: usize = 6;

/// What a variable kerning value turned into: the default master's value and, when the value
/// varies, the `(outer, inner)` index of its delta set in the GDEF `ItemVariationStore`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VarVal {
    pub default: i16,
    pub device: Option<(u16, u16)>,
}

/// Turns a pair value into value-record bytes (plain XAdvance, or XAdvance + variation device).
#[derive(Clone, Copy)]
struct ValueTable<'a> {
    var: Option<&'a [VarVal]>,
}

impl ValueTable<'_> {
    const STATIC: ValueTable<'static> = ValueTable { var: None };

    fn format(&self) -> u16 {
        if self.var.is_some() { VALUE_FORMAT_X_ADVANCE_VAR } else { VALUE_FORMAT_X_ADVANCE }
    }
    /// Bytes of one value record.
    fn rec(&self) -> usize {
        if self.var.is_some() { 4 } else { 2 }
    }
    fn entry(&self, v: i32) -> Option<VarVal> {
        let t = self.var?;
        usize::try_from(v - 1).ok().and_then(|i| t.get(i)).copied()
    }
    fn default_of(&self, v: i32) -> i16 {
        match self.var {
            None => v as i16,
            Some(_) => self.entry(v).map_or(0, |e| e.default),
        }
    }
    fn device(&self, v: i32) -> Option<(u16, u16)> {
        self.entry(v).and_then(|e| e.device)
    }
}

/// Device tables a run of values needs (unique, first-use order) and each value's offset to its
/// table (0 = none). `base` is where the first table sits relative to the offsets' origin.
fn device_layout(vt: ValueTable<'_>, values: impl Iterator<Item = i32>, base: usize) -> (Vec<(u16, u16)>, Vec<usize>) {
    let mut devs: Vec<(u16, u16)> = Vec::new();
    let mut offs = Vec::new();
    for v in values {
        match vt.device(v) {
            None => offs.push(0),
            Some(d) => {
                let k = devs.iter().position(|x| *x == d).unwrap_or_else(|| {
                    devs.push(d);
                    devs.len() - 1
                });
                offs.push(base + VAR_INDEX_LEN * k);
            }
        }
    }
    (devs, offs)
}

fn put_devices(v: &mut Vec<u8>, devs: &[(u16, u16)]) {
    for &(outer, inner) in devs {
        put16(v, outer);
        put16(v, inner);
        put16(v, 0x8000);
    }
}

/// How the pairs were laid out in the `PairPos` lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernLayout {
    /// One class-based format 2 subtable.
    Classes,
    /// Exact-pair format 1 subtables first, then one class-based format 2 subtable.
    Hybrid,
    /// Format 1 subtables only (the pairs do not class-compress better).
    Pairs,
}

/// What the kerning writer did with the model's pairs. Returned by [`kerning_stats`] so a front
/// end can report skipped pairs and the layout it got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KerningStats {
    /// Pairs in `Font::kerning`.
    pub pairs_input: usize,
    /// Pairs skipped because a glyph name does not exist in the font.
    pub pairs_unknown_glyph: usize,
    /// Pairs with value 0 (after overrides), which need no record.
    pub pairs_zero: usize,
    /// Pairs repeated for the same glyph pair; the last one wins.
    pub pairs_duplicate: usize,
    /// Distinct non-zero pairs written.
    pub pairs_used: usize,
    /// `None` when nothing was written.
    pub layout: Option<KernLayout>,
    /// Left classes of the format 2 subtable (including class 0); 0 for [`KernLayout::Pairs`].
    pub left_classes: usize,
    /// Right classes of the format 2 subtable (including class 0); 0 for [`KernLayout::Pairs`].
    pub right_classes: usize,
    /// Pairs stored as exact format 1 records.
    pub exact_pairs: usize,
    /// The lookup is wrapped in Extension (type 9) subtables.
    pub extension: bool,
    /// Size of the `GPOS` table, 0 when nothing was written.
    pub gpos_bytes: usize,
    /// Size of the legacy `kern` table, 0 when it is not written (OTF flavour, or too many pairs).
    pub kern_bytes: usize,
    /// TrueType flavour but more than [`LEGACY_KERN_MAX_PAIRS`] pairs: legacy `kern` skipped.
    pub legacy_kern_skipped: bool,
}

/// Finished kerning tables.
pub(crate) struct KernTables {
    pub gpos: Vec<u8>,
    pub kern: Option<Vec<u8>>,
    pub stats: KerningStats,
}

fn build_err(msg: impl Into<String>) -> Error {
    Error::Build(msg.into())
}

fn put16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_be_bytes());
}

fn put_i16(v: &mut Vec<u8>, x: i16) {
    v.extend_from_slice(&x.to_be_bytes());
}

/// Statistics for `font` without keeping the tables. `flavor` decides whether the legacy `kern`
/// table counts (TrueType only).
pub fn kerning_stats(font: &Font, flavor: Flavor) -> Result<KerningStats> {
    let norm = normalize(font);
    let empty = empty_stats(&norm);
    Ok(build_from(norm, flavor)?.map(|t| t.stats).unwrap_or(empty))
}

fn empty_stats(norm: &Normalized) -> KerningStats {
    KerningStats {
        pairs_input: norm.input,
        pairs_unknown_glyph: norm.unknown,
        pairs_zero: norm.zero,
        pairs_duplicate: norm.duplicate,
        pairs_used: 0,
        layout: None,
        left_classes: 0,
        right_classes: 0,
        exact_pairs: 0,
        extension: false,
        gpos_bytes: 0,
        kern_bytes: 0,
        legacy_kern_skipped: false,
    }
}

// ---------------------------------------------------------------------------------------------
// Normalisation
// ---------------------------------------------------------------------------------------------

struct Normalized {
    /// Distinct non-zero pairs sorted by `(left, right)`.
    pairs: Vec<Pair>,
    input: usize,
    unknown: usize,
    zero: usize,
    duplicate: usize,
}

fn normalize(font: &Font) -> Normalized {
    let mut ids: HashMap<&str, u16> = HashMap::with_capacity(font.glyphs.len());
    for (gid, g) in font.glyphs.iter().enumerate() {
        // The first glyph with a name wins, like `Font::glyph_by_name`.
        ids.entry(g.name.as_str()).or_insert(gid as u16);
    }
    let (mut unknown, mut duplicate) = (0usize, 0usize);
    let mut map: BTreeMap<(u16, u16), i16> = BTreeMap::new();
    for p in &font.kerning {
        let (Some(&l), Some(&r)) = (ids.get(p.left.as_str()), ids.get(p.right.as_str())) else {
            unknown += 1;
            continue;
        };
        if map.insert((l, r), p.value).is_some() {
            duplicate += 1;
        }
    }
    let total = map.len();
    let pairs: Vec<Pair> = map.into_iter().filter(|(_, v)| *v != 0).map(|((l, r), v)| (l, r, i32::from(v))).collect();
    Normalized { zero: total - pairs.len(), pairs, input: font.kerning.len(), unknown, duplicate }
}

// ---------------------------------------------------------------------------------------------
// Common layout building blocks
// ---------------------------------------------------------------------------------------------

/// Coverage table (format 1 list or format 2 ranges, whichever is smaller) for sorted unique glyphs.
fn coverage(glyphs: &[u16]) -> Vec<u8> {
    let mut ranges: Vec<(u16, u16, u16)> = Vec::new(); // (start, end, startCoverageIndex)
    for (i, &g) in glyphs.iter().enumerate() {
        match ranges.last_mut() {
            Some(r) if r.1.checked_add(1) == Some(g) => r.1 = g,
            _ => ranges.push((g, g, i as u16)),
        }
    }
    let mut v = Vec::new();
    if 4 + 6 * ranges.len() < 4 + 2 * glyphs.len() {
        put16(&mut v, 2);
        put16(&mut v, ranges.len() as u16);
        for (s, e, i) in ranges {
            put16(&mut v, s);
            put16(&mut v, e);
            put16(&mut v, i);
        }
    } else {
        put16(&mut v, 1);
        put16(&mut v, glyphs.len() as u16);
        for g in glyphs {
            put16(&mut v, *g);
        }
    }
    v
}

/// ClassDef (format 1 array or format 2 ranges, whichever is smaller). Glyphs absent from
/// `classes` (and class 0 entries) are class 0.
fn class_def(classes: &BTreeMap<u16, u16>) -> Vec<u8> {
    let nonzero: Vec<(u16, u16)> = classes.iter().filter(|(_, c)| **c != 0).map(|(g, c)| (*g, *c)).collect();
    let mut ranges: Vec<(u16, u16, u16)> = Vec::new();
    for &(g, c) in &nonzero {
        match ranges.last_mut() {
            Some(r) if r.2 == c && r.1.checked_add(1) == Some(g) => r.1 = g,
            _ => ranges.push((g, g, c)),
        }
    }
    let mut v = Vec::new();
    let format2_len = 4 + 6 * ranges.len();
    let format1_len = match (nonzero.first(), nonzero.last()) {
        (Some(a), Some(b)) => 6 + 2 * (b.0 as usize - a.0 as usize + 1),
        _ => usize::MAX,
    };
    if format1_len < format2_len {
        let (first, last) = (nonzero[0].0, nonzero[nonzero.len() - 1].0);
        put16(&mut v, 1);
        put16(&mut v, first);
        put16(&mut v, last - first + 1);
        let mut it = nonzero.iter().peekable();
        for g in first..=last {
            match it.peek() {
                Some(&&(pg, c)) if pg == g => {
                    put16(&mut v, c);
                    it.next();
                }
                _ => put16(&mut v, 0),
            }
        }
    } else {
        put16(&mut v, 2);
        put16(&mut v, ranges.len() as u16);
        for (s, e, c) in ranges {
            put16(&mut v, s);
            put16(&mut v, e);
            put16(&mut v, c);
        }
    }
    v
}

// ---------------------------------------------------------------------------------------------
// PairPos format 1 (exact pairs)
// ---------------------------------------------------------------------------------------------

/// Format 1 subtables for `pairs` (sorted by `(left, right)`). Split so that every `PairSet`
/// offset fits in 16 bits; `None` when a variable `PairSet` is too large for its device offsets.
fn pair_pos1(pairs: &[Pair], vt: ValueTable<'_>) -> Option<Vec<Vec<u8>>> {
    let mut sets: Vec<(u16, Vec<(u16, i32)>)> = Vec::new();
    for &(l, r, v) in pairs {
        match sets.last_mut() {
            Some((gl, list)) if *gl == l => list.push((r, v)),
            _ => sets.push((l, vec![(r, v)])),
        }
    }
    let mut out = Vec::new();
    let mut cur: Vec<&(u16, Vec<(u16, i32)>)> = Vec::new();
    let mut acc = 0usize; // bytes of the pair sets in `cur`
    for set in &sets {
        let n = cur.len() + 1;
        // Worst case start of this set: header + offsets + (list coverage) + sets before it.
        let start = 10 + 2 * n + 4 + 2 * n + acc;
        if start > u16::MAX as usize && !cur.is_empty() {
            out.push(pair_pos1_subtable(&cur, vt)?);
            cur.clear();
            acc = 0;
        }
        acc += pair_set_len(&set.1, vt);
        cur.push(set);
    }
    if !cur.is_empty() {
        out.push(pair_pos1_subtable(&cur, vt)?);
    }
    Some(out)
}

fn pair_set_len(list: &[(u16, i32)], vt: ValueTable<'_>) -> usize {
    let base = 2 + (2 + vt.rec()) * list.len();
    let (devs, _) = device_layout(vt, list.iter().map(|p| p.1), base);
    base + VAR_INDEX_LEN * devs.len()
}

fn pair_pos1_subtable(sets: &[&(u16, Vec<(u16, i32)>)], vt: ValueTable<'_>) -> Option<Vec<u8>> {
    let lefts: Vec<u16> = sets.iter().map(|s| s.0).collect();
    let cov = coverage(&lefts);
    let header = 10 + 2 * sets.len();
    let mut v = Vec::new();
    put16(&mut v, 1);
    put16(&mut v, header as u16);
    put16(&mut v, vt.format());
    put16(&mut v, 0);
    put16(&mut v, sets.len() as u16);
    let mut pos = header + cov.len();
    for s in sets {
        put16(&mut v, pos as u16);
        pos += pair_set_len(&s.1, vt);
    }
    v.extend(cov);
    for s in sets {
        // Device offsets in a PairSet are relative to the PairSet itself.
        let base = 2 + (2 + vt.rec()) * s.1.len();
        let (devs, offs) = device_layout(vt, s.1.iter().map(|p| p.1), base);
        if !devs.is_empty() && base + VAR_INDEX_LEN * (devs.len() - 1) > u16::MAX as usize {
            return None;
        }
        put16(&mut v, s.1.len() as u16);
        for (&(r, val), off) in s.1.iter().zip(&offs) {
            put16(&mut v, r);
            put_i16(&mut v, vt.default_of(val));
            if vt.var.is_some() {
                put16(&mut v, *off as u16);
            }
        }
        put_devices(&mut v, &devs);
    }
    Some(v)
}

// ---------------------------------------------------------------------------------------------
// PairPos format 2 (classes)
// ---------------------------------------------------------------------------------------------

struct Classed {
    /// Every left glyph with its class (class 0 included).
    left: BTreeMap<u16, u16>,
    /// Right glyphs with a non-zero class (class 0 is the all-zero column).
    right: BTreeMap<u16, u16>,
    n1: usize,
    n2: usize,
    /// Left groups: member glyphs (ascending) and the row's pair count.
    left_groups: Vec<(Vec<u16>, usize)>,
    /// Right groups (class = index + 1): member glyphs.
    right_groups: Vec<Vec<u16>>,
    /// Row-major `n1 x n2` values.
    matrix: Vec<i32>,
}

/// Group glyphs with identical kerning rows / columns. `pairs` must be sorted by `(left, right)`.
fn classify(pairs: &[Pair]) -> Classed {
    let mut rows: BTreeMap<u16, Vec<(u16, i32)>> = BTreeMap::new();
    for &(l, r, v) in pairs {
        rows.entry(l).or_default().push((r, v));
    }
    let mut by_row: BTreeMap<&Row, Vec<u16>> = BTreeMap::new();
    for (l, row) in &rows {
        by_row.entry(row).or_default().push(*l);
    }
    // Largest group first (class 0 costs nothing in the ClassDef), ties by lowest glyph id.
    let mut groups: Vec<(&Row, Vec<u16>)> = by_row.into_iter().collect();
    groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.1[0].cmp(&b.1[0])));

    let mut cols: BTreeMap<u16, BTreeMap<u16, i32>> = BTreeMap::new();
    for (gi, (row, _)) in groups.iter().enumerate() {
        for &(r, v) in row.iter() {
            cols.entry(r).or_default().insert(gi as u16, v);
        }
    }
    let mut by_col: BTreeMap<Vec<(u16, i32)>, Vec<u16>> = BTreeMap::new();
    for (r, col) in cols {
        by_col.entry(col.into_iter().collect()).or_default().push(r);
    }
    let mut right_groups: Vec<Vec<u16>> = by_col.into_values().collect();
    right_groups.sort_by_key(|g| g[0]);

    let (n1, n2) = (groups.len(), right_groups.len() + 1);
    let mut right = BTreeMap::new();
    for (i, g) in right_groups.iter().enumerate() {
        for &r in g {
            right.insert(r, (i + 1) as u16);
        }
    }
    let mut left = BTreeMap::new();
    let mut matrix = vec![0i32; n1.saturating_mul(n2).min(MATRIX_CAP / 2)];
    let fits = matrix.len() == n1 * n2;
    for (gi, (row, members)) in groups.iter().enumerate() {
        for &l in members {
            left.insert(l, gi as u16);
        }
        if fits {
            for &(r, v) in row.iter() {
                matrix[gi * n2 + right[&r] as usize] = v;
            }
        }
    }
    if !fits {
        matrix.clear();
    }
    let left_groups = groups.iter().map(|(row, m)| (m.clone(), row.len())).collect();
    Classed { left, right, n1, n2, left_groups, right_groups, matrix }
}

/// The class subtable, or `None` when it is too large or an offset would not fit.
fn pair_pos2(pairs: &[Pair], vt: ValueTable<'_>) -> Option<(Vec<u8>, usize, usize)> {
    if pairs.is_empty() {
        return None;
    }
    let c = classify(pairs);
    if c.matrix.is_empty() || c.n1 > u16::MAX as usize || c.n2 > u16::MAX as usize {
        return None;
    }
    let lefts: Vec<u16> = c.left.keys().copied().collect();
    let cov = coverage(&lefts);
    let cd1 = class_def(&c.left);
    let cd2 = class_def(&c.right);
    // The Class1Record matrix sits directly after the 16-byte header, then (variable fonts) the
    // `VariationIndex` device tables its cells point at, then the three offset tables; every one
    // of those offsets is 16 bits, so the matrix and devices must leave them in range.
    let matrix_len = c.matrix.len() * vt.rec();
    let (devs, dev_offs) = device_layout(vt, c.matrix.iter().copied(), 16 + matrix_len);
    let cov_off = 16 + matrix_len + VAR_INDEX_LEN * devs.len();
    let cd1_off = cov_off + cov.len();
    let cd2_off = cd1_off + cd1.len();
    if cd2_off > u16::MAX as usize {
        return None;
    }
    let mut v = Vec::with_capacity(cd2_off + cd2.len());
    put16(&mut v, 2);
    put16(&mut v, cov_off as u16);
    put16(&mut v, vt.format());
    put16(&mut v, 0);
    put16(&mut v, cd1_off as u16);
    put16(&mut v, cd2_off as u16);
    put16(&mut v, c.n1 as u16);
    put16(&mut v, c.n2 as u16);
    for (x, off) in c.matrix.iter().zip(&dev_offs) {
        put_i16(&mut v, vt.default_of(*x));
        if vt.var.is_some() {
            put16(&mut v, *off as u16);
        }
    }
    put_devices(&mut v, &devs);
    v.extend(cov);
    v.extend(cd1);
    v.extend(cd2);
    Some((v, c.n1, c.n2))
}

/// Exact pairs worth keeping out of the class matrix: glyphs whose row (left) or column (right)
/// is unique cost `2 * other_class_count` matrix bytes but only `4` bytes per pair as a format 1
/// record (`rec` = 2 bytes per value, 4 with a variation device). Repeated a few times because
/// peeling shrinks the matrix and merges classes.
fn pick_exceptions(pairs: &[Pair], vt: ValueTable<'_>) -> BTreeSet<(u16, u16)> {
    let rec = vt.rec();
    let mut exact: BTreeSet<(u16, u16)> = BTreeSet::new();
    let mut remaining: Vec<Pair> = pairs.to_vec();
    for _ in 0..4 {
        if remaining.is_empty() {
            break;
        }
        let c = classify(&remaining);
        let mut peel_left: BTreeSet<u16> = BTreeSet::new();
        for (members, row_len) in &c.left_groups {
            if members.len() == 1 && (2 + rec) * row_len + 6 < rec * c.n2 + 6 {
                peel_left.insert(members[0]);
            }
        }
        let mut per_right: BTreeMap<u16, usize> = BTreeMap::new();
        for &(_, r, _) in &remaining {
            *per_right.entry(r).or_default() += 1;
        }
        let mut peel_right: BTreeSet<u16> = BTreeSet::new();
        for g in &c.right_groups {
            if g.len() == 1 && (2 + rec) * per_right[&g[0]] < rec * c.n1 + 4 {
                peel_right.insert(g[0]);
            }
        }
        if peel_left.is_empty() && peel_right.is_empty() {
            break;
        }
        remaining.retain(|&(l, r, _)| {
            let peel = peel_left.contains(&l) || peel_right.contains(&r);
            if peel {
                exact.insert((l, r));
            }
            !peel
        });
    }
    exact
}

// ---------------------------------------------------------------------------------------------
// Lookup / GPOS assembly
// ---------------------------------------------------------------------------------------------

/// A candidate layout: the ordered subtables plus bookkeeping for the stats.
struct Candidate {
    layout: KernLayout,
    subtables: Vec<Vec<u8>>,
    left_classes: usize,
    right_classes: usize,
    exact_pairs: usize,
}

impl Candidate {
    fn size(&self) -> usize {
        self.subtables.iter().map(Vec::len).sum()
    }
}

fn candidates(pairs: &[Pair], vt: ValueTable<'_>) -> Vec<Candidate> {
    let mut out = Vec::new();
    if let Some((sub, n1, n2)) = pair_pos2(pairs, vt) {
        out.push(Candidate {
            layout: KernLayout::Classes,
            subtables: vec![sub],
            left_classes: n1,
            right_classes: n2,
            exact_pairs: 0,
        });
    }
    let exact = pick_exceptions(pairs, vt);
    if !exact.is_empty() && exact.len() < pairs.len() {
        let (ex, rest): (Vec<Pair>, Vec<Pair>) = pairs.iter().copied().partition(|&(l, r, _)| exact.contains(&(l, r)));
        if let (Some((sub, n1, n2)), Some(mut subtables)) = (pair_pos2(&rest, vt), pair_pos1(&ex, vt)) {
            subtables.push(sub);
            out.push(Candidate {
                layout: KernLayout::Hybrid,
                subtables,
                left_classes: n1,
                right_classes: n2,
                exact_pairs: ex.len(),
            });
        }
    }
    if let Some(subtables) = pair_pos1(pairs, vt) {
        out.push(Candidate {
            layout: KernLayout::Pairs,
            subtables,
            left_classes: 0,
            right_classes: 0,
            exact_pairs: pairs.len(),
        });
    }
    out
}

/// The Lookup table (type 2, or type 9 Extension when offsets would overflow). Returns the bytes
/// and whether Extension was needed.
fn lookup_table(subtables: &[Vec<u8>]) -> (Vec<u8>, bool) {
    let k = subtables.len();
    let header = 6 + 2 * k;
    let mut offsets = Vec::with_capacity(k);
    let mut pos = header;
    for s in subtables {
        offsets.push(pos);
        pos += s.len();
    }
    let extension = offsets.iter().any(|&o| o > u16::MAX as usize);
    let mut v = Vec::new();
    if !extension {
        put16(&mut v, 2);
        put16(&mut v, 0);
        put16(&mut v, k as u16);
        for o in offsets {
            put16(&mut v, o as u16);
        }
        for s in subtables {
            v.extend(s);
        }
        return (v, false);
    }
    put16(&mut v, 9);
    put16(&mut v, 0);
    put16(&mut v, k as u16);
    for i in 0..k {
        put16(&mut v, (header + 8 * i) as u16);
    }
    let mut sub_pos = header + 8 * k;
    for (i, sub) in subtables.iter().enumerate() {
        let ext_pos = header + 8 * i;
        put16(&mut v, 1); // ExtensionPosFormat1
        put16(&mut v, 2); // extensionLookupType: PairPos
        v.extend_from_slice(&((sub_pos - ext_pos) as u32).to_be_bytes());
        sub_pos += sub.len();
    }
    for s in subtables {
        v.extend(s);
    }
    (v, true)
}

/// Wrap one lookup in a GPOS table: scripts `DFLT` + `latn` -> default language system -> `kern`.
fn gpos_table(lookup: &[u8]) -> Vec<u8> {
    let lang_sys = {
        let mut v = Vec::new();
        put16(&mut v, 0); // lookupOrderOffset
        put16(&mut v, 0xFFFF); // requiredFeatureIndex
        put16(&mut v, 1);
        put16(&mut v, 0);
        v
    };
    let script = {
        let mut v = Vec::new();
        put16(&mut v, 4); // defaultLangSysOffset
        put16(&mut v, 0); // langSysCount
        v.extend(&lang_sys);
        v
    };
    let mut script_list = Vec::new();
    put16(&mut script_list, 2);
    script_list.extend_from_slice(b"DFLT");
    put16(&mut script_list, 14);
    script_list.extend_from_slice(b"latn");
    put16(&mut script_list, (14 + script.len()) as u16);
    script_list.extend(&script);
    script_list.extend(&script);

    let mut feature_list = Vec::new();
    put16(&mut feature_list, 1);
    feature_list.extend_from_slice(b"kern");
    put16(&mut feature_list, 8);
    put16(&mut feature_list, 0); // featureParams
    put16(&mut feature_list, 1);
    put16(&mut feature_list, 0); // lookup index

    let mut lookup_list = Vec::new();
    put16(&mut lookup_list, 1);
    put16(&mut lookup_list, 4);
    lookup_list.extend(lookup);

    let mut v = Vec::new();
    put16(&mut v, 1);
    put16(&mut v, 0);
    let script_off = 10usize;
    let feature_off = script_off + script_list.len();
    let lookup_off = feature_off + feature_list.len();
    put16(&mut v, script_off as u16);
    put16(&mut v, feature_off as u16);
    put16(&mut v, lookup_off as u16);
    v.extend(script_list);
    v.extend(feature_list);
    v.extend(lookup_list);
    v
}

// ---------------------------------------------------------------------------------------------
// Legacy kern
// ---------------------------------------------------------------------------------------------

/// `kern` version 0 with one horizontal format 0 subtable. `pairs` must be sorted and at most
/// [`LEGACY_KERN_MAX_PAIRS`] long.
fn legacy_kern(pairs: &[Pair]) -> Vec<u8> {
    let n = pairs.len();
    let entry_selector = if n == 0 { 0 } else { n.ilog2() as u16 };
    let search_range = if n == 0 { 0u16 } else { ((1usize << entry_selector) * 6) as u16 };
    let range_shift = (n * 6) as u16 - search_range;
    let mut v = Vec::with_capacity(18 + 6 * n);
    put16(&mut v, 0); // table version
    put16(&mut v, 1); // nTables
    put16(&mut v, 0); // subtable version
    put16(&mut v, (14 + 6 * n) as u16);
    put16(&mut v, 0x0001); // coverage: horizontal, format 0
    put16(&mut v, n as u16);
    put16(&mut v, search_range);
    put16(&mut v, entry_selector);
    put16(&mut v, range_shift);
    for &(l, r, val) in pairs {
        put16(&mut v, l);
        put16(&mut v, r);
        put_i16(&mut v, val as i16);
    }
    v
}

// ---------------------------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------------------------

/// Build `GPOS` (and, for TrueType, `kern`) for `font`, or `None` when it has no usable pair.
pub(crate) fn build_kerning(font: &Font, flavor: Flavor) -> Result<Option<KernTables>> {
    build_from(normalize(font), flavor)
}

fn build_from(norm: Normalized, flavor: Flavor) -> Result<Option<KernTables>> {
    if norm.pairs.is_empty() {
        return Ok(None);
    }
    let pairs = &norm.pairs;
    let best = candidates(pairs, ValueTable::STATIC)
        .into_iter()
        .min_by_key(Candidate::size) // first minimal wins: classes, hybrid, pairs
        .ok_or_else(|| build_err("GPOS kern: no layout candidate"))?;
    let (lookup, extension) = lookup_table(&best.subtables);
    let gpos = gpos_table(&lookup);

    let legacy_ok = flavor == Flavor::TrueType && pairs.len() <= LEGACY_KERN_MAX_PAIRS;
    let kern = legacy_ok.then(|| legacy_kern(pairs));
    let stats = KerningStats {
        pairs_input: norm.input,
        pairs_unknown_glyph: norm.unknown,
        pairs_zero: norm.zero,
        pairs_duplicate: norm.duplicate,
        pairs_used: pairs.len(),
        layout: Some(best.layout),
        left_classes: best.left_classes,
        right_classes: best.right_classes,
        exact_pairs: best.exact_pairs,
        extension,
        gpos_bytes: gpos.len(),
        kern_bytes: kern.as_ref().map_or(0, Vec::len),
        legacy_kern_skipped: flavor == Flavor::TrueType && !legacy_ok,
    };
    Ok(Some(KernTables { gpos, kern, stats }))
}

// ---------------------------------------------------------------------------------------------
// Variable kerning
// ---------------------------------------------------------------------------------------------

/// Kerning of every master of a variable font, merged by glyph pair.
pub(crate) struct VarKern {
    /// `(left, right, id)` sorted by `(left, right)`; `id` = 1 + index into `vectors`.
    pairs: Vec<Pair>,
    /// Distinct value vectors: `[default, master 0, master 1, ...]` (caller's master order). A
    /// pair absent in a master is 0 there; a vector that is zero everywhere is dropped.
    pub vectors: Vec<Vec<i16>>,
}

/// Merge the default and every master's kerning. `None` when no pair has a non-zero value.
pub(crate) fn normalize_var(font: &Font) -> Option<VarKern> {
    let var = font.variation.as_ref()?;
    let mut ids: HashMap<&str, u16> = HashMap::with_capacity(font.glyphs.len());
    for (gid, g) in font.glyphs.iter().enumerate() {
        ids.entry(g.name.as_str()).or_insert(gid as u16);
    }
    let sources: Vec<&[myfonty_model::KernPair]> =
        std::iter::once(font.kerning.as_slice()).chain(var.masters.iter().map(|m| m.kerning.as_slice())).collect();
    let mut table: BTreeMap<(u16, u16), Vec<i16>> = BTreeMap::new();
    for (k, pairs) in sources.iter().enumerate() {
        for p in *pairs {
            let (Some(&l), Some(&r)) = (ids.get(p.left.as_str()), ids.get(p.right.as_str())) else { continue };
            table.entry((l, r)).or_insert_with(|| vec![0; sources.len()])[k] = p.value;
        }
    }
    let mut vectors: Vec<Vec<i16>> = Vec::new();
    let mut by_vector: BTreeMap<Vec<i16>, i32> = BTreeMap::new();
    let mut pairs: Vec<Pair> = Vec::new();
    for ((l, r), vec) in table {
        if vec.iter().all(|v| *v == 0) {
            continue;
        }
        let next = vectors.len() as i32 + 1;
        let id = *by_vector.entry(vec.clone()).or_insert(next);
        if id == next {
            vectors.push(vec);
        }
        pairs.push((l, r, id));
    }
    (!pairs.is_empty()).then_some(VarKern { pairs, vectors })
}

/// The variable `GPOS` table.
pub(crate) struct VarGpos {
    pub gpos: Vec<u8>,
}

/// Build `GPOS` for `kern`, with each vector's default value and `VariationIndex` from `vals`
/// (index = vector id - 1).
pub(crate) fn build_var_gpos(kern: &VarKern, vals: &[VarVal]) -> Result<VarGpos> {
    let vt = ValueTable { var: Some(vals) };
    let best = candidates(&kern.pairs, vt)
        .into_iter()
        .min_by_key(Candidate::size)
        .ok_or_else(|| build_err("GPOS kern: a kerning row is too large for variable device tables"))?;
    let (lookup, _extension) = lookup_table(&best.subtables);
    Ok(VarGpos { gpos: gpos_table(&lookup) })
}

#[cfg(test)]
mod tests {
    use read_fonts::{FontData, FontRead, tables::gpos::Gpos};

    use super::*;

    /// Read every pair back out of a GPOS table with read-fonts (format 1 and 2, extension aware).
    /// `pairs` of earlier subtables take precedence, like a shaper applying the first match.
    pub(crate) fn read_pairs(gpos: &[u8], glyph_count: u16) -> BTreeMap<(u16, u16), i16> {
        use read_fonts::tables::gpos::{ExtensionSubtable, PairPos, PositionLookup};
        let table = Gpos::read(FontData::new(gpos)).unwrap();
        let lookups = table.lookup_list().unwrap();
        assert_eq!(lookups.lookup_count(), 1);
        let mut subs: Vec<PairPos> = Vec::new();
        match lookups.lookups().get(0).unwrap() {
            PositionLookup::Pair(l) => {
                for s in l.subtables().iter() {
                    subs.push(s.unwrap());
                }
            }
            PositionLookup::Extension(l) => {
                for s in l.subtables().iter() {
                    match s.unwrap() {
                        ExtensionSubtable::Pair(e) => subs.push(e.extension().unwrap()),
                        _ => panic!("extension of a non-pair lookup"),
                    }
                }
            }
            _ => panic!("unexpected lookup type"),
        }
        let mut out = BTreeMap::new();
        for sub in subs {
            let mut this = BTreeMap::new();
            match sub {
                PairPos::Format1(f) => {
                    for (cov_idx, left) in f.coverage().unwrap().iter().enumerate() {
                        let set = f.pair_sets().get(cov_idx).unwrap();
                        for rec in set.pair_value_records().iter() {
                            let rec = rec.unwrap();
                            let v = rec.value_record1().x_advance().unwrap();
                            this.insert((left.to_u32() as u16, rec.second_glyph().to_u16()), v);
                        }
                    }
                }
                PairPos::Format2(f) => {
                    let (cd1, cd2) = (f.class_def1().unwrap(), f.class_def2().unwrap());
                    let n2 = f.class2_count() as usize;
                    let rows: Vec<_> = f.class1_records().iter().map(|r| r.unwrap()).collect();
                    for left in f.coverage().unwrap().iter() {
                        let c1 = cd1.get(left) as usize;
                        for right in 0..glyph_count {
                            let c2 = cd2.get(read_fonts::types::GlyphId::new(right as u32)) as usize;
                            assert!(c1 < rows.len() && c2 < n2);
                            let v = rows[c1].class2_records().get(c2).unwrap().value_record1().x_advance().unwrap();
                            if v != 0 {
                                this.insert((left.to_u32() as u16, right), v);
                            }
                        }
                    }
                }
                _ => panic!("unexpected PairPos format"),
            }
            for (k, v) in this {
                out.entry(k).or_insert(v);
            }
        }
        out
    }

    fn model_pairs(names: &[String], p: &[Pair]) -> Vec<myfonty_model::KernPair> {
        p.iter()
            .map(|&(l, r, v)| myfonty_model::KernPair {
                left: names[l as usize].clone(),
                right: names[r as usize].clone(),
                value: v as i16,
            })
            .collect()
    }

    /// A structured kerning matrix over `n` glyphs: `lg` left groups x `rg` right groups.
    fn structured(n: u16, lg: u16, rg: u16) -> Vec<Pair> {
        let mut v = Vec::new();
        for l in 1..n {
            for r in 1..n {
                let (a, b) = (l % lg, r % rg);
                let val = ((a as i32 * 7 + b as i32 * 13) % 11 - 5) as i16 * 10;
                if val != 0 {
                    v.push((l, r, i32::from(val)));
                }
            }
        }
        v
    }

    fn font_with(n: u16, pairs: &[Pair]) -> Font {
        use myfonty_model::{FontMetrics, FontNames, Glyph, GlyphKind, StyleConfig};
        let glyphs: Vec<Glyph> = (0..n)
            .map(|i| Glyph {
                name: if i == 0 { ".notdef".into() } else { format!("g{i}") },
                codepoints: vec![],
                ligature: None,
                feature: None,
                alternate_of: None,
                outline: kurbo::BezPath::new(),
                advance: 500,
                kind: GlyphKind::Generated,
                source: None,
            })
            .collect();
        let names: Vec<String> = glyphs.iter().map(|g| g.name.clone()).collect();
        Font {
            names: FontNames::default(),
            style: StyleConfig::default(),
            metrics: FontMetrics {
                units_per_em: 1000,
                ascent: 800,
                descent: 200,
                line_gap: 0,
                cap_height: 700,
                x_height: 500,
                underline_position: -100,
                underline_thickness: 50,
            },
            glyphs,
            timestamp: 0,
            kerning: model_pairs(&names, pairs),
            variation: None,
        }
    }

    fn roundtrip(n: u16, pairs: &[Pair]) -> KernTables {
        let font = font_with(n, pairs);
        let t = build_kerning(&font, Flavor::TrueType).unwrap().unwrap();
        let want: BTreeMap<(u16, u16), i16> = pairs.iter().map(|&(l, r, v)| ((l, r), v as i16)).collect();
        assert_eq!(read_pairs(&t.gpos, n), want);
        t
    }

    #[test]
    fn small_list_prefers_exact_pairs() {
        let t = roundtrip(10, &[(1, 2, -40), (3, 4, -20), (5, 6, 15)]);
        assert_eq!(t.stats.layout, Some(KernLayout::Pairs));
        assert_eq!(t.stats.pairs_used, 3);
        assert!(!t.stats.extension);
    }

    #[test]
    fn structured_matrix_class_compresses() {
        let pairs = structured(41, 5, 6);
        assert!(pairs.len() > 1200, "{} pairs", pairs.len());
        let t = roundtrip(41, &pairs);
        assert_eq!(t.stats.layout, Some(KernLayout::Classes));
        assert!(t.stats.left_classes <= 5 && t.stats.right_classes <= 7, "{:?}", t.stats);
        // 1,200+ raw pairs would be 4 bytes each as format 1; classes are an order of magnitude less.
        assert!(t.gpos.len() < 1000, "gpos is {} bytes", t.gpos.len());
    }

    #[test]
    fn outlier_glyphs_use_exact_pairs_hybrid() {
        let mut pairs = structured(41, 3, 3);
        // Two glyphs with unique rows and a few random extra pairs: they must not inflate the matrix.
        pairs.retain(|&(l, _, _)| l != 7 && l != 8);
        for r in [3u16, 9, 20, 33] {
            pairs.push((7, r, -i32::from(r)));
            pairs.push((8, r + 1, -i32::from(r) - 1));
        }
        pairs.sort();
        let t = roundtrip(41, &pairs);
        assert_ne!(t.stats.layout, Some(KernLayout::Pairs));
        assert!(t.stats.exact_pairs > 0 || t.stats.layout == Some(KernLayout::Classes));
    }

    #[test]
    fn unknown_zero_and_duplicate_pairs_are_counted() {
        let mut font = font_with(6, &[(1, 2, -50), (2, 3, 0), (4, 5, -10)]);
        font.kerning.push(myfonty_model::KernPair { left: "nope".into(), right: "g1".into(), value: -5 });
        font.kerning.push(myfonty_model::KernPair { left: "g1".into(), right: "missing".into(), value: -5 });
        font.kerning.push(myfonty_model::KernPair { left: "g1".into(), right: "g2".into(), value: -60 });
        let s = kerning_stats(&font, Flavor::TrueType).unwrap();
        assert_eq!(s.pairs_input, 6);
        assert_eq!(s.pairs_unknown_glyph, 2);
        assert_eq!(s.pairs_zero, 1);
        assert_eq!(s.pairs_duplicate, 1);
        assert_eq!(s.pairs_used, 2);
        let t = build_kerning(&font, Flavor::TrueType).unwrap().unwrap();
        assert_eq!(read_pairs(&t.gpos, 6), BTreeMap::from([((1, 2), -60), ((4, 5), -10)]));
    }

    #[test]
    fn no_usable_pairs_writes_nothing() {
        let mut font = font_with(4, &[]);
        assert!(build_kerning(&font, Flavor::TrueType).unwrap().is_none());
        font.kerning.push(myfonty_model::KernPair { left: "x".into(), right: "y".into(), value: -5 });
        assert!(build_kerning(&font, Flavor::Cff).unwrap().is_none());
        let s = kerning_stats(&font, Flavor::Cff).unwrap();
        assert_eq!((s.pairs_input, s.pairs_unknown_glyph, s.pairs_used, s.layout), (1, 1, 0, None));
    }

    #[test]
    fn legacy_kern_only_for_truetype_and_within_limit() {
        let pairs = [(1u16, 2u16, -40i32), (1, 3, -10), (2, 1, 5)];
        let font = font_with(5, &pairs);
        let tt = build_kerning(&font, Flavor::TrueType).unwrap().unwrap();
        let k = tt.kern.unwrap();
        assert_eq!(k.len(), 18 + 6 * 3);
        assert_eq!(&k[..4], &[0, 0, 0, 1]); // version 0, one subtable
        assert_eq!(u16::from_be_bytes([k[6], k[7]]) as usize, 14 + 18); // subtable length
        assert_eq!(u16::from_be_bytes([k[10], k[11]]), 3); // nPairs
        // searchRange = 6 * 2^floor(log2 3) = 12, entrySelector 1, rangeShift 18 - 12
        assert_eq!(&k[12..18], &[0, 12, 0, 1, 0, 6]);
        assert!(build_kerning(&font, Flavor::Cff).unwrap().unwrap().kern.is_none());

        // 10,921 distinct pairs: legacy kern skipped with a note, GPOS still complete.
        let many: Vec<Pair> = (1..=100u16)
            .flat_map(|l| (1..=110u16).map(move |r| (l, r, -(((l * 31 + r * 17) % 90 + 1) as i32))))
            .collect();
        assert_eq!(many.len(), 11_000);
        let font = font_with(120, &many[..LEGACY_KERN_MAX_PAIRS + 1]);
        let t = build_kerning(&font, Flavor::TrueType).unwrap().unwrap();
        assert!(t.kern.is_none() && t.stats.legacy_kern_skipped);
        let font = font_with(120, &many[..LEGACY_KERN_MAX_PAIRS]);
        let t = build_kerning(&font, Flavor::TrueType).unwrap().unwrap();
        let k = t.kern.unwrap();
        assert_eq!(u16::from_be_bytes([k[6], k[7]]) as usize, 14 + 6 * LEGACY_KERN_MAX_PAIRS);
        assert!(!t.stats.legacy_kern_skipped);
    }

    #[test]
    fn large_unstructured_font_uses_extension_and_splits() {
        // Pseudo-random values over ~3,000 glyphs force many unique rows: format 1 only, > 64 KiB.
        let n = 3000u16;
        let mut map: BTreeMap<(u16, u16), i16> = BTreeMap::new();
        let mut x = 12345u32;
        for l in 1..n {
            for _ in 0..12 {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                let r = 1 + (x >> 8) as u16 % (n - 1);
                map.insert((l, r), -(((x >> 20) % 200) as i16) - 1);
            }
        }
        let pairs: Vec<Pair> = map.into_iter().map(|((l, r), v)| (l, r, i32::from(v))).collect();
        let t = roundtrip(n, &pairs);
        assert!(t.stats.extension, "{:?}", t.stats);
        assert_eq!(t.stats.layout, Some(KernLayout::Pairs));
        assert!(t.gpos.len() > 65_535);
    }

    #[test]
    fn deterministic() {
        let font = font_with(41, &structured(41, 5, 6));
        let a = build_kerning(&font, Flavor::TrueType).unwrap().unwrap();
        let b = build_kerning(&font, Flavor::TrueType).unwrap().unwrap();
        assert_eq!((a.gpos, a.kern), (b.gpos, b.kern));
    }

    #[test]
    fn coverage_and_classdef_pick_the_smaller_format() {
        assert_eq!(coverage(&[3, 4, 5, 6, 7]), [0, 2, 0, 1, 0, 3, 0, 7, 0, 0]);
        assert_eq!(coverage(&[3, 9]), [0, 1, 0, 2, 0, 3, 0, 9]);
        let dense: BTreeMap<u16, u16> = (10..20).map(|g| (g, 1 + g % 2)).collect();
        assert_eq!(class_def(&dense)[..2], [0, 1]); // alternating classes: array wins
        let runs: BTreeMap<u16, u16> = (10..20).map(|g| (g, 1)).collect();
        assert_eq!(class_def(&runs), [0, 2, 0, 1, 0, 10, 0, 19, 0, 1]);
        assert_eq!(class_def(&BTreeMap::new()), [0, 2, 0, 0]);
    }
}
