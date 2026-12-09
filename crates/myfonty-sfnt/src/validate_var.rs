//! Variable-font checks for [`crate::validate`] (codes MF110-MF119 and MF160-MF169, see docs/VARIABLE.md).
//!
//! Everything here is skipped for a static font: the checks only run when the font has an `fvar`
//! table or any other variation table (`gvar`, `avar`, `HVAR`, `MVAR`).

use std::collections::HashSet;

use read_fonts::{
    FontRef, TableProvider,
    tables::{
        glyf::Glyph as GlyfGlyph,
        gpos::{ExtensionSubtable, PairPos, PositionLookup, ValueRecord},
        layout::DeviceOrVariationIndex,
        variations::{DeltaSetIndexMap, ItemVariationStore},
    },
    types::{F2Dot14, GlyphId, Tag},
};

use read_fonts::tables::os2::SelectionFlags;

use crate::validate::Report;

const NAME_ID_NONE: u16 = 0xFFFF;

/// Everything the table checks need to know about the axes.
struct Axes {
    count: u16,
    /// `(tag, min, default, max)` per axis.
    list: Vec<(Tag, f64, f64, f64)>,
}

pub(crate) fn check_variable(font: &FontRef, truetype: bool, n_glyphs: u16, r: &mut Report) {
    let has = |t: &[u8; 4]| font.table_data(Tag::new(t)).is_some();
    let var_tables = [b"gvar", b"avar", b"HVAR", b"MVAR"];
    let any_var = var_tables.iter().any(|t| has(t));
    if !has(b"fvar") {
        if any_var {
            r.err("MF110", "variation tables are present but the font has no fvar table");
        }
        // A GDEF store without any axis cannot be evaluated either.
        if let Some(store) = font.gdef().ok().and_then(|g| g.item_var_store()).and_then(Result::ok) {
            r.err("MF110", "GDEF has an ItemVariationStore but the font has no fvar table");
            let _ = store;
        }
        return;
    }
    let names: HashSet<u16> =
        font.name().map(|n| n.name_record().iter().map(|rec| rec.name_id().to_u16()).collect()).unwrap_or_default();
    let Some(axes) = check_fvar(font, &names, r) else { return };

    if truetype && !has(b"gvar") {
        r.warn("MF119", "fvar is present but there is no gvar table: the glyph outlines do not vary");
    }
    if !truetype {
        r.warn("MF119", "fvar on a CFF-flavoured font: CFF2 variable outlines are not produced by MyFonty");
    }
    check_weight_default(font, &axes, r);
    if has(b"STAT") {
        check_stat(font, &axes, &names, r);
    }
    if has(b"avar") {
        check_avar(font, &axes, r);
    }
    if has(b"gvar") {
        check_gvar(font, &axes, n_glyphs, r);
    }
    if has(b"HVAR") {
        check_hvar(font, &axes, n_glyphs, r);
    }
    if has(b"MVAR") {
        check_mvar(font, &axes, r);
        check_mvar_values(font, &axes, r);
    }
    check_weight_names(font, &axes, r);
    let gdef_store = font.gdef().ok().and_then(|g| g.item_var_store()).and_then(Result::ok);
    if let Some(store) = &gdef_store {
        check_store(store, &axes, "GDEF", "MF117", r);
    }
    if has(b"GPOS") {
        check_gpos_devices(font, gdef_store.as_ref(), r);
    }
}

fn check_fvar(font: &FontRef, names: &HashSet<u16>, r: &mut Report) -> Option<Axes> {
    let fvar = match font.fvar() {
        Ok(f) => f,
        Err(e) => {
            r.err("MF110", format!("fvar does not parse: {e}"));
            return None;
        }
    };
    let records = match fvar.axes() {
        Ok(a) => a,
        Err(e) => {
            r.err("MF110", format!("fvar axis records do not parse: {e}"));
            return None;
        }
    };
    if records.is_empty() {
        r.err("MF110", "fvar declares no axes");
        return None;
    }
    let mut list = Vec::new();
    let mut seen: HashSet<Tag> = HashSet::new();
    for a in records {
        let (min, def, max) = (a.min_value().to_f64(), a.default_value().to_f64(), a.max_value().to_f64());
        let tag = a.axis_tag();
        if !(min <= def && def <= max) {
            r.err("MF110", format!("fvar axis `{tag}`: need min <= default <= max, got {min} / {def} / {max}"));
        }
        if !seen.insert(tag) {
            r.err("MF110", format!("fvar axis `{tag}` is declared twice"));
        }
        let id = a.axis_name_id().to_u16();
        if !names.contains(&id) {
            r.err("MF111", format!("fvar axis `{tag}` names name ID {id}, which is not in the name table"));
        }
        list.push((tag, min, def, max));
    }
    let axes = Axes { count: list.len() as u16, list };
    match fvar.instances() {
        Ok(instances) => {
            for (i, inst) in instances.iter().enumerate() {
                let inst = match inst {
                    Ok(x) => x,
                    Err(e) => {
                        r.err("MF111", format!("fvar instance {i} does not parse: {e}"));
                        break;
                    }
                };
                if inst.coordinates.len() != axes.list.len() {
                    r.err(
                        "MF111",
                        format!("fvar instance {i} has {} coordinates for {} axes", inst.coordinates.len(), axes.count),
                    );
                    continue;
                }
                for (c, (tag, min, _, max)) in inst.coordinates.iter().zip(&axes.list) {
                    let v = c.get().to_f64();
                    if v < *min || v > *max {
                        r.err(
                            "MF111",
                            format!("fvar instance {i}: `{tag}` = {v} is outside the axis range {min}..={max}"),
                        );
                    }
                }
                let id = inst.subfamily_name_id.to_u16();
                if id != NAME_ID_NONE && !names.contains(&id) {
                    r.err("MF111", format!("fvar instance {i} names subfamily name ID {id}, which is missing"));
                }
                if let Some(ps) = inst.post_script_name_id {
                    let id = ps.to_u16();
                    if id != NAME_ID_NONE && !names.contains(&id) {
                        r.err("MF111", format!("fvar instance {i} names PostScript name ID {id}, which is missing"));
                    }
                }
            }
        }
        Err(e) => r.err("MF111", format!("fvar instances do not parse: {e}")),
    }
    Some(axes)
}

fn check_weight_default(font: &FontRef, axes: &Axes, r: &mut Report) {
    let (Ok(os2), Some((_, _, def, _))) = (font.os2(), axes.list.iter().find(|a| a.0 == Tag::new(b"wght"))) else {
        return;
    };
    let w = f64::from(os2.us_weight_class());
    if (w - def).abs() > 0.5 {
        r.warn("MF119", format!("OS/2.usWeightClass is {w} but the wght axis default is {def}"));
    }
}

fn check_stat(font: &FontRef, axes: &Axes, names: &HashSet<u16>, r: &mut Report) {
    use read_fonts::tables::stat::AxisValue;
    let stat = match font.stat() {
        Ok(s) => s,
        Err(e) => {
            r.err("MF112", format!("STAT does not parse: {e}"));
            return;
        }
    };
    let design = match stat.design_axes() {
        Ok(d) => d,
        Err(e) => {
            r.err("MF112", format!("STAT design axes do not parse: {e}"));
            return;
        }
    };
    for a in design {
        let id = a.axis_name_id().to_u16();
        if !names.contains(&id) {
            r.err("MF112", format!("STAT axis `{}` names name ID {id}, which is missing", a.axis_tag()));
        }
    }
    for (tag, ..) in &axes.list {
        if !design.iter().any(|d| d.axis_tag() == *tag) {
            r.warn("MF112", format!("fvar axis `{tag}` has no STAT design axis"));
        }
    }
    if let Some(id) = stat.elided_fallback_name_id() {
        let id = id.to_u16();
        if !names.contains(&id) {
            r.err("MF112", format!("STAT elidedFallbackNameID {id} is not in the name table"));
        }
    }
    let Some(values) = stat.offset_to_axis_values() else { return };
    let values = match values {
        Ok(v) => v,
        Err(e) => {
            r.err("MF112", format!("STAT axis value array does not parse: {e}"));
            return;
        }
    };
    let n_axes = design.len() as u16;
    for (i, v) in values.axis_values().iter().enumerate() {
        let v = match v {
            Ok(v) => v,
            Err(e) => {
                r.err("MF112", format!("STAT axis value {i} does not parse: {e}"));
                continue;
            }
        };
        let (name_id, axis_indexes): (u16, Vec<u16>) = match &v {
            AxisValue::Format1(t) => (t.value_name_id().to_u16(), vec![t.axis_index()]),
            AxisValue::Format2(t) => (t.value_name_id().to_u16(), vec![t.axis_index()]),
            AxisValue::Format3(t) => (t.value_name_id().to_u16(), vec![t.axis_index()]),
            AxisValue::Format4(t) => {
                (t.value_name_id().to_u16(), t.axis_values().iter().map(|a| a.axis_index()).collect())
            }
        };
        if !names.contains(&name_id) {
            r.err("MF112", format!("STAT axis value {i} names name ID {name_id}, which is missing"));
        }
        if axis_indexes.iter().any(|a| *a >= n_axes) {
            r.err("MF112", format!("STAT axis value {i} refers to a design axis >= {n_axes}"));
        }
    }
}

fn check_avar(font: &FontRef, axes: &Axes, r: &mut Report) {
    let avar = match font.avar() {
        Ok(a) => a,
        Err(e) => {
            r.err("MF113", format!("avar does not parse: {e}"));
            return;
        }
    };
    if avar.axis_count() != axes.count {
        r.err("MF113", format!("avar has {} axis maps, fvar has {} axes", avar.axis_count(), axes.count));
    }
    for (i, map) in avar.axis_segment_maps().iter().enumerate() {
        let Ok(map) = map else {
            r.err("MF113", format!("avar segment map {i} does not parse"));
            break;
        };
        let m = map.axis_value_maps();
        if m.is_empty() {
            continue;
        }
        let pts: Vec<(f64, f64)> =
            m.iter().map(|p| (p.from_coordinate().to_f64(), p.to_coordinate().to_f64())).collect();
        if pts.windows(2).any(|w| w[0].0 >= w[1].0 || w[0].1 > w[1].1) {
            r.err(
                "MF113",
                format!("avar segment map {i}: from-coordinates must increase and to-coordinates must not decrease"),
            );
        }
        for fixed in [(-1.0, -1.0), (0.0, 0.0), (1.0, 1.0)] {
            if !pts.contains(&fixed) {
                r.warn("MF113", format!("avar segment map {i} lacks the required ({}, {}) mapping", fixed.0, fixed.1));
            }
        }
    }
}

/// Point count of a glyph (without phantom points).
fn glyph_points(font: &FontRef, gid: u16) -> Option<usize> {
    let head = font.head().ok()?;
    let loca = font.loca(head.index_to_loc_format() == 1).ok()?;
    let glyf = font.glyf().ok()?;
    Some(match loca.get_glyf(GlyphId::new(gid as u32), &glyf).ok()? {
        None => 0,
        Some(GlyfGlyph::Simple(s)) => s.num_points(),
        Some(GlyfGlyph::Composite(c)) => c.components().count(),
    })
}

fn check_gvar(font: &FontRef, axes: &Axes, n_glyphs: u16, r: &mut Report) {
    let gvar = match font.gvar() {
        Ok(g) => g,
        Err(e) => {
            r.err("MF114", format!("gvar does not parse: {e}"));
            return;
        }
    };
    if gvar.axis_count() != axes.count {
        r.err("MF114", format!("gvar has {} axes, fvar has {}", gvar.axis_count(), axes.count));
        return;
    }
    if gvar.glyph_count() != n_glyphs {
        r.err("MF114", format!("gvar describes {} glyphs, maxp.numGlyphs is {n_glyphs}", gvar.glyph_count()));
        return;
    }
    match gvar.shared_tuples() {
        Ok(shared) => {
            for (i, t) in shared.tuples().iter().enumerate() {
                match t {
                    Ok(t) => {
                        if (0..t.len()).any(|a| t.get(a).is_some_and(|c| c.to_f32().abs() > 1.0)) {
                            r.err("MF114", format!("gvar shared tuple {i} has a coordinate outside -1..=1"));
                        }
                    }
                    Err(e) => r.err("MF114", format!("gvar shared tuple {i} does not parse: {e}")),
                }
            }
        }
        Err(e) => {
            r.err("MF114", format!("gvar shared tuples do not parse: {e}"));
            return;
        }
    }
    let offsets = gvar.glyph_variation_data_offsets();
    let mut prev = 0u32;
    for g in 0..=n_glyphs as usize {
        match offsets.get(g) {
            Ok(o) => {
                if o.get() < prev {
                    r.err("MF114", format!("gvar glyph data offsets decrease at glyph {g}"));
                    return;
                }
                prev = o.get();
            }
            Err(_) => {
                r.err("MF114", "gvar glyph data offset array is truncated");
                return;
            }
        }
    }
    let mut bad_counts: Vec<String> = Vec::new();
    for gid in 0..n_glyphs {
        let data = match gvar.glyph_variation_data(GlyphId::new(gid as u32)) {
            Ok(None) => continue,
            Ok(Some(d)) => d,
            Err(e) => {
                r.err("MF115", format!("gvar data of glyph {gid} does not parse: {e}"));
                continue;
            }
        };
        let Some(points) = glyph_points(font, gid) else { continue };
        let total = points + 4;
        for (t, tuple) in data.tuples().enumerate() {
            let peak = tuple.peak();
            if (0..peak.len()).any(|a| peak.get(a).is_some_and(|c| c.to_f32().abs() > 1.0)) {
                r.err("MF115", format!("gvar glyph {gid} tuple {t}: peak coordinate outside -1..=1"));
            }
            if let (Some(s), Some(e)) = (tuple.intermediate_start(), tuple.intermediate_end()) {
                for a in 0..s.len() {
                    let (s, p, e) = (
                        s.get(a).map_or(0.0, |c| c.to_f32()),
                        peak.get(a).map_or(0.0, |c| c.to_f32()),
                        e.get(a).map_or(0.0, |c| c.to_f32()),
                    );
                    if s > p || p > e {
                        r.err("MF115", format!("gvar glyph {gid} tuple {t}: region start/peak/end are not ordered"));
                    }
                }
            }
            let all = tuple.has_deltas_for_all_points();
            let mut count = 0usize;
            let mut last: Option<u16> = None;
            for d in tuple.deltas() {
                count += 1;
                if last.is_some_and(|l| d.position <= l) {
                    r.err("MF115", format!("gvar glyph {gid} tuple {t}: point numbers are not ascending"));
                    break;
                }
                last = Some(d.position);
                if d.position as usize >= total {
                    r.err(
                        "MF115",
                        format!(
                            "gvar glyph {gid} tuple {t}: point {} >= {total} (glyph points + 4 phantom)",
                            d.position
                        ),
                    );
                    break;
                }
            }
            if all && count != total {
                bad_counts.push(format!("glyph {gid} tuple {t}: {count} deltas for {total} points"));
            } else if !all && count == 0 {
                r.err("MF115", format!("gvar glyph {gid} tuple {t} has no deltas"));
            }
        }
    }
    if let Some(first) = bad_counts.first() {
        r.err(
            "MF115",
            format!(
                "{} gvar tuple(s) do not match glyf point count + 4 phantom points (first: {first})",
                bad_counts.len()
            ),
        );
    }
}

/// Structure of an `ItemVariationStore`; the `(itemCount per subtable)` list is returned for index checks.
fn check_store(store: &ItemVariationStore, axes: &Axes, table: &str, code: &str, r: &mut Report) -> Option<Vec<u16>> {
    let regions = match store.variation_region_list() {
        Ok(l) => l,
        Err(e) => {
            r.err(code, format!("{table}: variation region list does not parse: {e}"));
            return None;
        }
    };
    if regions.axis_count() != axes.count {
        r.err(code, format!("{table}: region list has {} axes, fvar has {}", regions.axis_count(), axes.count));
    }
    for (i, reg) in regions.variation_regions().iter().enumerate() {
        match reg {
            Ok(reg) => {
                for a in reg.region_axes() {
                    let (s, p, e) = (a.start_coord().to_f32(), a.peak_coord().to_f32(), a.end_coord().to_f32());
                    if !(-1.0..=1.0).contains(&s) || !(-1.0..=1.0).contains(&e) || s > p || p > e {
                        r.err(code, format!("{table}: region {i} has start/peak/end {s}/{p}/{e}"));
                    }
                }
            }
            Err(e) => r.err(code, format!("{table}: region {i} does not parse: {e}")),
        }
    }
    let mut counts = Vec::new();
    for (i, d) in store.item_variation_data().iter().enumerate() {
        match d {
            None => counts.push(0),
            Some(Ok(d)) => {
                if d.region_indexes().iter().any(|ri| ri.get() >= regions.region_count()) {
                    r.err(code, format!("{table}: ItemVariationData {i} names a region >= {}", regions.region_count()));
                }
                let items = d.item_count();
                let row = d.get_delta_row_len();
                if d.delta_sets().len() < items as usize * row {
                    r.err(
                        code,
                        format!(
                            "{table}: ItemVariationData {i} delta sets are shorter than {items} rows of {row} bytes"
                        ),
                    );
                }
                counts.push(items);
            }
            Some(Err(e)) => {
                r.err(code, format!("{table}: ItemVariationData {i} does not parse: {e}"));
                counts.push(0);
            }
        }
    }
    Some(counts)
}

fn index_ok(counts: &[u16], outer: u16, inner: u16) -> bool {
    counts.get(outer as usize).is_some_and(|n| inner < *n)
}

fn check_map(
    map: Option<Result<DeltaSetIndexMap, read_fonts::ReadError>>,
    counts: &[u16],
    n: u16,
    what: &str,
    r: &mut Report,
) {
    let Some(map) = map else { return };
    let map = match map {
        Ok(m) => m,
        Err(e) => {
            r.err("MF116", format!("HVAR {what} mapping does not parse: {e}"));
            return;
        }
    };
    let mut bad = 0usize;
    for gid in 0..n as u32 {
        match map.get(gid) {
            Ok(i) => {
                if !index_ok(counts, i.outer, i.inner) {
                    bad += 1;
                }
            }
            Err(_) => bad += 1,
        }
    }
    if bad > 0 {
        r.err("MF116", format!("HVAR {what} mapping: {bad} glyph(s) point at a missing delta set"));
    }
}

fn check_hvar(font: &FontRef, axes: &Axes, n_glyphs: u16, r: &mut Report) {
    let hvar = match font.hvar() {
        Ok(h) => h,
        Err(e) => {
            r.err("MF116", format!("HVAR does not parse: {e}"));
            return;
        }
    };
    let store = match hvar.item_variation_store() {
        Ok(s) => s,
        Err(e) => {
            r.err("MF116", format!("HVAR item variation store does not parse: {e}"));
            return;
        }
    };
    let Some(counts) = check_store(&store, axes, "HVAR", "MF116", r) else { return };
    match hvar.advance_width_mapping() {
        Some(m) => check_map(Some(m), &counts, n_glyphs, "advance", r),
        // No mapping: the glyph id is the inner index of delta set 0.
        None => {
            if counts.first().is_none_or(|n| (*n as u32) < n_glyphs as u32) {
                r.err(
                    "MF116",
                    format!("HVAR has no advance mapping and its first delta-set table has fewer than {n_glyphs} rows"),
                );
            }
        }
    }
    check_map(hvar.lsb_mapping(), &counts, n_glyphs, "lsb", r);
    check_map(hvar.rsb_mapping(), &counts, n_glyphs, "rsb", r);
}

fn check_mvar(font: &FontRef, axes: &Axes, r: &mut Report) {
    let mvar = match font.mvar() {
        Ok(m) => m,
        Err(e) => {
            r.err("MF116", format!("MVAR does not parse: {e}"));
            return;
        }
    };
    let Some(store) = mvar.item_variation_store() else {
        if mvar.value_record_count() > 0 {
            r.err("MF116", "MVAR has value records but no item variation store");
        }
        return;
    };
    let store = match store {
        Ok(s) => s,
        Err(e) => {
            r.err("MF116", format!("MVAR item variation store does not parse: {e}"));
            return;
        }
    };
    let Some(counts) = check_store(&store, axes, "MVAR", "MF116", r) else { return };
    for rec in mvar.value_records().iter().flatten() {
        if !index_ok(&counts, rec.delta_set_outer_index(), rec.delta_set_inner_index()) {
            r.err("MF116", format!("MVAR `{}` points at a missing delta set", rec.value_tag()));
        }
    }
}

fn check_gpos_devices(font: &FontRef, store: Option<&ItemVariationStore>, r: &mut Report) {
    let Ok(gpos) = font.gpos() else { return };
    let Ok(lookups) = gpos.lookup_list() else { return };
    let counts: Option<Vec<u16>> = store.map(|s| {
        s.item_variation_data().iter().map(|d| d.and_then(Result::ok).map_or(0, |d| d.item_count())).collect()
    });
    let mut checked = 0usize;
    let mut bad = 0usize;
    let mut missing_store = false;
    let mut check = |rec: &ValueRecord| {
        for dev in [rec.x_placement_device(), rec.y_placement_device(), rec.x_advance_device(), rec.y_advance_device()]
            .into_iter()
            .flatten()
        {
            let Ok(DeviceOrVariationIndex::VariationIndex(vi)) = dev else { continue };
            checked += 1;
            match &counts {
                None => missing_store = true,
                Some(c) => {
                    if !index_ok(c, vi.delta_set_outer_index(), vi.delta_set_inner_index()) {
                        bad += 1;
                    }
                }
            }
        }
    };
    for li in 0..lookups.lookup_count() {
        let Ok(lookup) = lookups.lookups().get(li as usize) else { continue };
        let mut subs: Vec<PairPos> = Vec::new();
        match lookup {
            PositionLookup::Pair(l) => subs.extend(l.subtables().iter().flatten()),
            PositionLookup::Extension(l) => {
                for s in l.subtables().iter().flatten() {
                    if let ExtensionSubtable::Pair(e) = s
                        && let Ok(p) = e.extension()
                    {
                        subs.push(p);
                    }
                }
            }
            _ => {}
        }
        for sub in subs {
            match sub {
                PairPos::Format1(f) => {
                    for set in f.pair_sets().iter().flatten() {
                        for rec in set.pair_value_records().iter().flatten() {
                            check(rec.value_record1());
                            check(rec.value_record2());
                        }
                    }
                }
                PairPos::Format2(f) => {
                    for c1 in f.class1_records().iter().flatten() {
                        for c2 in c1.class2_records().iter().flatten() {
                            check(c2.value_record1());
                            check(c2.value_record2());
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if missing_store {
        r.err("MF118", "GPOS uses VariationIndex device tables but GDEF has no ItemVariationStore");
    }
    if bad > 0 {
        r.err("MF118", format!("{bad} of {checked} GPOS VariationIndex device table(s) reference a missing delta set"));
    }
}

// ---------------------------------------------------------------------------------------------
// MF160-MF169: metrics variation and agreement between the named weights (docs/VARIABLE.md)
// ---------------------------------------------------------------------------------------------

/// Every `MVAR` tag of the registry (https://learn.microsoft.com/en-us/typography/opentype/spec/mvar).
const MVAR_TAGS: &[&[u8; 4]] = &[
    b"hasc", b"hdsc", b"hlgp", b"hcla", b"hcld", b"hcof", b"hcrn", b"hcrs", b"vasc", b"vdsc", b"vlgp", b"vcof",
    b"vcrn", b"vcrs", b"xhgt", b"cpht", b"sbxs", b"sbys", b"sbxo", b"sbyo", b"spxs", b"spys", b"spxo", b"spyo",
    b"strs", b"stro", b"unds", b"undo", b"gsp0", b"gsp1", b"gsp2", b"gsp3", b"gsp4", b"gsp5", b"gsp6", b"gsp7",
    b"gsp8", b"gsp9", b"gspa", b"gspb", b"gspc", b"gspd", b"gspe", b"gspf",
];

/// A `name` string by ID (the Windows English record preferred).
fn name_string(font: &FontRef, id: u16) -> Option<String> {
    let name = font.name().ok()?;
    let data = name.string_data();
    let mut found: Option<String> = None;
    for rec in name.name_record() {
        if rec.name_id().to_u16() != id {
            continue;
        }
        if let Ok(s) = rec.string(data) {
            let text = s.chars().collect::<String>();
            if rec.platform_id() == 3 && rec.language_id() == 0x409 {
                return Some(text);
            }
            found.get_or_insert(text);
        }
    }
    found
}

/// MF160 (tags) and MF161 (values at the axis extremes) of `MVAR`.
fn check_mvar_values(font: &FontRef, axes: &Axes, r: &mut Report) {
    let Ok(mvar) = font.mvar() else { return };
    let records: Vec<_> = mvar.value_records().iter().flatten().collect();
    let tags: Vec<Tag> = records.iter().map(|rec| rec.value_tag()).collect();
    for (i, t) in tags.iter().enumerate() {
        if !MVAR_TAGS.iter().any(|k| Tag::new(k) == *t) {
            r.warn("MF160", format!("MVAR value tag `{t}` is not in the registry: no renderer will apply it"));
        }
        if tags[..i].contains(t) {
            r.err("MF160", format!("MVAR value tag `{t}` appears twice"));
        }
    }
    if tags.windows(2).any(|w| w[0].to_be_bytes() > w[1].to_be_bytes()) {
        r.err("MF160", "MVAR value records are not in binary order of their tag (binary search would miss records)");
    }
    let upem = font.head().map(|h| f64::from(h.units_per_em())).unwrap_or(1000.0);
    let base = |tag: &[u8; 4]| -> Option<f64> {
        Some(match tag {
            b"unds" => f64::from(font.post().ok()?.underline_thickness().to_i16()),
            b"undo" => f64::from(font.post().ok()?.underline_position().to_i16()),
            b"strs" => f64::from(font.os2().ok()?.y_strikeout_size()),
            b"stro" => f64::from(font.os2().ok()?.y_strikeout_position()),
            b"hasc" => f64::from(font.hhea().ok()?.ascender().to_i16()),
            b"hdsc" => f64::from(font.hhea().ok()?.descender().to_i16()),
            b"xhgt" => f64::from(font.os2().ok()?.sx_height()?),
            b"cpht" => f64::from(font.os2().ok()?.s_cap_height()?),
            _ => return None,
        })
    };
    for (ai, (axis, ..)) in axes.list.iter().enumerate() {
        for extreme in [-1.0f32, 1.0] {
            let coords: Vec<F2Dot14> =
                (0..axes.list.len()).map(|i| F2Dot14::from_f32(if i == ai { extreme } else { 0.0 })).collect();
            for tag in [b"unds", b"strs", b"undo", b"stro", b"hasc", b"hdsc", b"xhgt", b"cpht"] {
                let Some(b) = base(tag) else { continue };
                // An unset base (0: the font does not state the metric) is not judged.
                if matches!(tag, b"unds" | b"strs" | b"xhgt" | b"cpht") && b <= 0.0 {
                    continue;
                }
                let Some(d) = mvar.metric_delta(Tag::new(tag), &coords) else { continue };
                let v = b + d.to_f64();
                let name = String::from_utf8_lossy(tag).into_owned();
                let at = format!("at `{axis}` = {}", if extreme < 0.0 { "min" } else { "max" });
                match tag {
                    b"unds" | b"strs" if v < 1.0 => {
                        r.err("MF161", format!("MVAR `{name}` gives {v:.0} {at}: the line would vanish"));
                    }
                    b"unds" | b"strs" if v > upem / 3.0 => {
                        r.warn("MF161", format!("MVAR `{name}` gives {v:.0} {at}: more than a third of the em"));
                    }
                    b"hasc" if v <= 0.0 => r.err("MF161", format!("MVAR `hasc` gives {v:.0} {at}")),
                    b"hdsc" if v >= 0.0 => r.err("MF161", format!("MVAR `hdsc` gives {v:.0} {at}")),
                    b"xhgt" | b"cpht" if v <= 0.0 => r.err("MF161", format!("MVAR `{name}` gives {v:.0} {at}")),
                    _ => {}
                }
            }
        }
    }
}

/// Agreement between the names of the weights: MF162 (the default instance and the style names of
/// the font) and MF163 (every named instance has a STAT value with the same name).
fn check_weight_names(font: &FontRef, axes: &Axes, r: &mut Report) {
    let Some(wi) = axes.list.iter().position(|a| a.0 == Tag::new(b"wght")) else { return };
    let Ok(fvar) = font.fvar() else { return };
    let Ok(instances) = fvar.instances() else { return };
    let def = axes.list[wi].2;
    let mut named: Vec<(f64, String)> = Vec::new();
    for inst in instances.iter().flatten() {
        let Some(c) = inst.coordinates.get(wi) else { continue };
        if let Some(n) = name_string(font, inst.subfamily_name_id.to_u16()) {
            named.push((c.get().to_f64(), n));
        }
    }
    // "Bold Italic" and "Bold" are the same weight (the italic is the `ital` axis value); every plain
    // name (Regular, Normal, Roman, Book, nothing) is one weight too.
    let norm = |s: &str| {
        let n = s.split_whitespace().filter(|t| !t.eq_ignore_ascii_case("italic")).collect::<Vec<_>>().join(" ");
        if n.is_empty() || ["regular", "normal", "roman", "book"].contains(&n.to_ascii_lowercase().as_str()) {
            "regular".to_string()
        } else {
            n.to_ascii_lowercase()
        }
    };
    // MF162: the default instance and the style the font names itself with.
    if let Some((_, inst)) = named.iter().find(|(w, _)| (*w - def).abs() < 0.5) {
        let style = name_string(font, 17).or_else(|| name_string(font, 2));
        if let Some(style) = style
            && norm(&style) != norm(inst)
        {
            r.warn(
                "MF162",
                format!("the named instance at the default weight is `{inst}` but the font's style name is `{style}`"),
            );
        }
        if let (Some(id2), Ok(os2)) = (name_string(font, 2), font.os2()) {
            let bold_bit = os2.fs_selection().contains(SelectionFlags::BOLD);
            let bold_name = id2.split_whitespace().any(|t| t.eq_ignore_ascii_case("bold"));
            if bold_bit != bold_name {
                r.warn("MF162", format!("OS/2.fsSelection BOLD is {bold_bit} but the style name (ID 2) is `{id2}`"));
            }
        }
    }
    // MF163: STAT values for the named instances.
    if let Ok(stat) = font.stat()
        && let Ok(design) = stat.design_axes()
        && let Some(ai) = design.iter().position(|d| d.axis_tag() == Tag::new(b"wght"))
        && let Some(Ok(values)) = stat.offset_to_axis_values()
    {
        use read_fonts::tables::stat::AxisValue;
        let mut stat_values: Vec<(f64, String)> = Vec::new();
        for v in values.axis_values().iter().flatten() {
            let (idx, value, id) = match &v {
                AxisValue::Format1(t) => (t.axis_index(), t.value().to_f64(), t.value_name_id().to_u16()),
                AxisValue::Format3(t) => (t.axis_index(), t.value().to_f64(), t.value_name_id().to_u16()),
                _ => continue,
            };
            if usize::from(idx) == ai
                && let Some(n) = name_string(font, id)
            {
                stat_values.push((value, n));
            }
        }
        if !stat_values.is_empty() {
            for (w, n) in &named {
                match stat_values.iter().find(|(x, _)| (x - w).abs() < 0.5) {
                    None => r.warn("MF163", format!("fvar instance `{n}` (wght {w}) has no STAT axis value")),
                    Some((_, sn)) if !norm(sn).eq_ignore_ascii_case(&norm(n)) => {
                        r.warn("MF163", format!("fvar instance `{n}` (wght {w}) is called `{sn}` in STAT"))
                    }
                    _ => {}
                }
            }
        }
    }
}
