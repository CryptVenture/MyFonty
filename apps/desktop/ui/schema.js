// The single table the settings UI is generated from: labels, ranges, help text.
// Defaults are NOT here; they come from the backend (`get_default_config`) so the model stays the
// only source of truth. Paths address fields of the Config JSON exactly as the model serialises it.
//
// Field types: text | textarea | opt-text | number | opt-number | bool | select | cards | slider | scale | dir | formats | license | file | files

import { PACKAGE_LICENSES } from './package.js';

const I16 = 32767;

/** Shared by Settings and the Build view: the version is raised only after a successful build. */
const BUMP_FIELD = {
  path: 'output.bump_version', label: 'After a successful build, increase the version', type: 'select',
  help: 'Patch adds 0.001 (1.000 to 1.001), minor adds 0.010 and clears the patch digit (1.234 to 1.240), major adds 1.000 (1.234 to 2.000). Saved in the project.',
  options: [
    { value: 'none', label: 'Leave it as it is' },
    { value: 'patch', label: 'Patch (+0.001)' },
    { value: 'minor', label: 'Minor (+0.010)' },
    { value: 'major', label: 'Major (+1.000)' },
  ],
};

export const SECTIONS = [
  {
    id: 'names', title: 'Names & license',
    blurb: 'What the font is called and who made it. Blank optional fields are derived from the family and style.',
    groups: [
      { title: 'Naming', fields: [
        { path: 'names.family', label: 'Family name', type: 'text', help: 'Shown in font menus, e.g. “WebVentures”.' },
        { path: 'names.subfamily', label: 'Style name', type: 'text', placeholder: 'Derived from weight and italic', help: 'Regular, Bold, Italic… Leave empty to derive it from the Style panel.' },
        { path: 'names.full_name', label: 'Full name', type: 'opt-text', placeholder: 'Family + style' },
        { path: 'names.postscript_name', label: 'PostScript name', type: 'opt-text', placeholder: 'Derived', help: 'No spaces; used by some apps and by CFF.' },
        { path: 'names.version', label: 'Version', type: 'text', placeholder: '1.000', help: 'Major.Minor, for example 1.000. Written as “Version 1.000”.' },
        { path: 'names.description', label: 'Description', type: 'textarea', wide: true },
      ] },
      { title: 'Credits', fields: [
        { path: 'names.designer', label: 'Designer', type: 'text' },
        { path: 'names.designer_url', label: 'Designer URL', type: 'text', inputmode: 'url' },
        { path: 'names.manufacturer', label: 'Manufacturer', type: 'text' },
        { path: 'names.vendor_url', label: 'Vendor URL', type: 'text', inputmode: 'url' },
        { path: 'names.vendor_id', label: 'Vendor ID', type: 'text', maxlength: 4, help: 'Four characters (OS/2 achVendID).' },
      ] },
      { title: 'License', fields: [
        { path: 'names.copyright', label: 'Copyright notice', type: 'text', wide: true, placeholder: 'Copyright (c) 2026 Your Name' },
        { path: 'names.trademark', label: 'Trademark', type: 'text', wide: true },
        { path: 'names.license_choice', label: 'License', type: 'license', wide: true, help: 'Choosing a standard license fills in the text and URL below, and the distribution package follows it. Your own text is never replaced without asking.' },
        { path: 'names.license', label: 'License text', type: 'textarea', wide: true, help: 'Embedded in the font’s name table.' },
        { path: 'names.license_url', label: 'License URL', type: 'text', wide: true, inputmode: 'url' },
      ] },
    ],
  },
  {
    id: 'style', title: 'Style',
    blurb: 'Weight and slant as recorded in the font. These do not change the drawings.',
    groups: [{ title: 'Classification', fields: [
      { path: 'style.weight', label: 'Weight', type: 'number', int: true, min: 1, max: 1000, step: 100, help: '400 is Regular, 700 is Bold.' },
      { path: 'style.width', label: 'Width class', type: 'number', int: true, min: 1, max: 9, help: '5 is normal; 1 is ultra-condensed, 9 ultra-expanded.' },
      { path: 'style.italic', label: 'This font is itself italic', type: 'bool', help: 'Marks the whole font as italic, for a family that is italic from end to end. To add an italic next to an upright family, use the Italics section instead.' },
      { path: 'style.italic_angle', label: 'Italic angle', type: 'number', min: -45, max: 45, step: 0.5, unit: '°', help: 'Only for a font marked italic above. Negative leans right.' },
    ] }],
  },
  {
    id: 'weights', title: 'Weights',
    blurb: 'Make a family with more than one weight. Your SVG folder is the base; add weights you draw yourself or let MyFonty synthesize them, and build one variable font plus the static styles.',
    custom: 'weights',
    groups: [
      { title: 'What to build', fields: [
        { path: 'synthesis.auto_weights', label: 'Make the standard weights for me', type: 'bool', help: 'Light, Regular, Medium, SemiBold, Bold, ExtraBold and Black are synthesized from your glyphs, around the base weight you set under Style. Weights you add yourself below replace this automatic set.' },
        { path: 'synthesis.detect_weight', label: 'Build the family around the detected weight', type: 'bool', help: 'MyFonty measures how heavy your drawing really is (stem thickness against cap height). When that disagrees with the weight you declared under Style, build the family around the measured weight, so Bold is not unreadably heavy on an already heavy design. Your declared weight is never changed.' },
        { path: 'synthesis.limit_range', label: 'Only make weights the design can take', type: 'bool', help: 'Drop weights whose strokes would close counters or collapse thin details, and say why. Turn off to force every standard weight.' },
        { path: 'variable.enabled', label: 'Build the variable font', type: 'bool', help: 'One font file that covers every weight in between (TTF, WOFF, WOFF2). Browsers and design apps let you pick any weight.' },
        { path: 'variable.static_instances', label: 'Build one font file per style', type: 'bool', help: 'A separate font for the base, every extra weight and every instance, in each selected format (OTF and EOT included).' },
      ] },
      { title: 'Synthesized weights', fields: [
        { path: 'synthesis.strength', label: 'Strength', type: 'slider', min: 0.1, max: 4, step: 0.05, unit: '×', help: 'How strongly a synthesized weight differs from the base. 1 changes stems by about the weight difference; below 1 is subtler, above 1 is stronger.' },
        { path: 'synthesis.contrast', label: 'Contrast', type: 'opt-number', min: 0, max: 1, step: 0.05, placeholder: 'Automatic', help: 'How much less horizontal strokes change than vertical ones. 0 thickens both equally, 1 leaves horizontals alone. Empty measures it from your H.' },
        { path: 'synthesis.corners', label: 'Corners', type: 'select', options: [
          { value: 'miter', label: 'Sharp (mitered)' },
          { value: 'round', label: 'Rounded' },
          { value: 'bevel', label: 'Cut (beveled)' },
        ], help: 'How outer corners look when strokes grow. Sharp suits geometric and angular designs; rounded softens everything.' },
        { path: 'synthesis.miter_limit', label: 'Sharp corner limit', type: 'number', min: 1, max: 20, step: 0.5, help: 'Very acute corners would turn into long spikes; beyond this ratio they are cut instead. Only used for sharp corners.' },
        { path: 'synthesis.keep_heights', label: 'Keep baseline and heights', type: 'bool', help: 'Heavier weights do not grow taller: x-height, cap height and baseline stay where they are.' },
        { path: 'synthesis.respace', label: 'Space each weight again', type: 'bool', help: 'Recompute side bearings and kerning for every synthesized weight, so bold text is not cramped.' },
      ] },
    ],
  },
  {
    id: 'italics', title: 'Italics',
    blurb: 'Add an italic to the family: slanted from your upright glyphs, drawn by you, or a mix (drawn where you have a glyph, slanted where you do not). It follows every weight, including the variable font.',
    custom: 'italics',
    groups: [
      { title: 'What to build', fields: [
        { path: 'italic.enabled', label: 'Make an italic of the family', type: 'bool', help: 'Writes Family-Italic, Family-BoldItalic and so on next to the upright files, plus a variable italic font when there are weights. Off by default.' },
        { path: 'italic.angle', label: 'Angle', type: 'slider', min: -30, max: 30, step: 0.5, unit: '°', help: 'How far the italic leans to the right. 12° is the usual slant; 0 adds no slant, which suits a font that already leans (a script or brush face); a negative angle leans to the left.' },
        { path: 'italic.compensate', label: 'Keep stem thickness', type: 'bool', help: 'A slanted stem looks thinner than an upright one. Widen the vertical strokes of synthesized glyphs slightly so they keep their weight.' },
      ] },
    ],
  },
  {
    id: 'metrics', title: 'Metrics',
    blurb: 'How SVG drawings are scaled onto the baseline, and how much space they get.',
    diagram: true,
    groups: [
      { title: 'Em square and line spacing', fields: [
        { path: 'metrics.units_per_em', label: 'Units per em', type: 'number', int: true, min: 16, max: 16384, help: '1000 is customary for CFF; 2048 for TrueType.' },
        { path: 'metrics.ascent', label: 'Ascent', type: 'number', int: true, min: 0, max: I16, unit: 'units', help: 'Distance above the baseline.' },
        { path: 'metrics.descent', label: 'Descent', type: 'number', int: true, min: 0, max: I16, unit: 'units', help: 'Distance below the baseline, as a positive number.' },
        { path: 'metrics.line_gap', label: 'Line gap', type: 'number', int: true, min: 0, max: I16, unit: 'units' },
        { path: 'metrics.cap_height', label: 'Cap height', type: 'number', int: true, min: 1, max: I16, unit: 'units', help: 'Target height of flat capitals when scale is automatic.' },
      ] },
      { title: 'Scale', fields: [
        { path: 'metrics.scale', label: 'Scale', type: 'scale', wide: true, help: 'Automatic scales the median flat capital (E F H I L T Z) to the cap height. Fixed uses font units per SVG unit directly.' },
      ] },
      { title: 'Vertical placement', fields: [
        { path: 'metrics.vertical', label: 'Baseline', type: 'cards', wide: true, options: [
          { value: 'auto', label: 'Auto', help: 'Uses frame when at least 80% of the files share one viewBox height, otherwise tight.' },
          { value: 'frame', label: 'Frame', help: 'Every file keeps the same artboard. The baseline sits at a fixed fraction of the viewBox height.' },
          { value: 'tight', label: 'Tight', help: 'Each viewBox is cropped to its artwork. The baseline is inferred per glyph (descenders hang, round letters overshoot).' },
        ] },
        { path: 'metrics.frame_baseline', label: 'Frame baseline', type: 'number', min: 0, max: 1, step: 0.01, help: 'Fraction of viewBox height from the top (frame mode). 0.8 leaves 20% below the baseline.' },
      ] },
      { title: 'Horizontal spacing', fields: [
        { path: 'metrics.horizontal', label: 'Advance width', type: 'cards', wide: true, options: [
          { value: 'auto', label: 'Auto', help: 'Uses ink when the viewBox width matches the artwork (within 2%), otherwise frame.' },
          { value: 'ink', label: 'Ink', help: 'Advance is the artwork width plus the side bearing on each side.' },
          { value: 'frame', label: 'Frame', help: 'Advance is the viewBox width, so your own side bearings are kept.' },
        ] },
        { path: 'metrics.side_bearing', label: 'Side bearing', type: 'number', int: true, min: -I16, max: I16, unit: 'units', help: 'Added each side of the ink in ink mode.' },
        { path: 'metrics.space_width', label: 'Space width', type: 'opt-number', int: true, min: 0, max: 65535, unit: 'units', placeholder: '25% of em', help: 'Advance of the generated space glyph.' },
      ] },
      { title: 'Curves', fields: [
        { path: 'metrics.tolerance', label: 'TrueType tolerance', type: 'number', min: 0.01, max: 10, step: 0.05, unit: 'units', help: 'Largest error allowed when cubic curves become quadratic.' },
      ] },
    ],
  },
  {
    id: 'spacing', title: 'Spacing & kerning',
    blurb: 'How much room each glyph gets on either side, and how pairs such as A and V are pulled together.',
    custom: 'spacing',
    groups: [
      { title: 'Spacing', fields: [
        { path: 'spacing.mode', label: 'Side bearings', type: 'cards', wide: true, options: [
          { value: 'auto', label: 'Auto', help: 'MyFonty measures every glyph and sets its side bearings so letters look evenly spaced. Best for most fonts.' },
          { value: 'uniform', label: 'Uniform', help: 'Every glyph gets the same space on each side (Metrics, side bearing). Predictable, but narrow letters can look loose.' },
          { value: 'keep', label: 'Keep', help: 'Use the spacing already drawn in your SVG files. Choose this when you spaced the artwork yourself.' },
        ] },
        { path: 'spacing.looseness', label: 'Looseness', type: 'slider', min: 0.3, max: 3, step: 0.05, unit: '×', help: 'Scales the automatic spacing. 1 is normal; below 1 sets text tighter, above 1 looser.' },
        { path: 'spacing.depth', label: 'Sampling depth', type: 'number', min: 0, max: 60, step: 1, unit: '% of x-height', help: 'How far into the letter shape the automatic spacing looks. Higher values let neighbouring letters tuck closer into open shapes such as C or T.' },
        { path: 'spacing.tracking', label: 'Tracking', type: 'number', int: true, min: -I16, max: I16, unit: 'units', help: 'Added to both side bearings of every glyph. Positive spreads the font out, negative tightens it.' },
      ] },
      { title: 'Kerning', fields: [
        { path: 'spacing.kerning', label: 'Automatic kerning', type: 'select', options: [
          { value: 'auto', label: 'Automatic pairs (measured)' },
          { value: 'off', label: 'Off (only your manual pairs)' },
        ], help: 'Automatic kerning measures the gap between common letter pairs and adjusts the outliers.' },
        { path: 'spacing.kern_threshold', label: 'Smallest adjustment', type: 'number', int: true, min: 0, max: 65535, unit: 'units', help: 'Pairs that would move less than this are skipped, which keeps the font small.' },
        { path: 'spacing.kern_limit', label: 'Largest adjustment', type: 'number', int: true, min: 0, max: 65535, unit: 'units', help: 'No automatic pair may move more than this. 0 means no limit.' },
      ] },
    ],
  },
  {
    id: 'features', title: 'Features',
    blurb: 'OpenType substitutions built from special file names.',
    groups: [{ title: 'Substitutions', fields: [
      { path: 'features.ligatures', label: 'Ligatures', type: 'bool', help: 'Build liga from files like f_i.svg.' },
      { path: 'features.alternates', label: 'Alternates', type: 'bool', help: 'Expose files like a.alt and g.ss01 through stylistic sets.' },
    ] }],
  },
  {
    id: 'input', title: 'Source files',
    blurb: 'Where the SVG glyphs are read from and how clashes are settled.',
    groups: [{ title: 'Folder', fields: [
      { path: 'input.dir', label: 'SVG folder', type: 'dir', wide: true, help: 'Changing this reloads every glyph.' },
      { path: 'input.recursive', label: 'Include subfolders', type: 'bool' },
      { path: 'input.pua', label: 'Private Use Area for unmapped files', type: 'bool', help: 'Give files without a Unicode name a PUA codepoint instead of leaving them unencoded.' },
      { path: 'input.prefer', label: 'When two files claim one character', type: 'select', options: [
        { value: 'error', label: 'Stop with an error' },
        { value: 'first', label: 'Use the first file' },
        { value: 'last', label: 'Use the last file' },
        { value: 'largest', label: 'Use the largest drawing' },
      ] },
    ] }],
  },
  {
    id: 'output', title: 'Output formats',
    blurb: 'What a build writes. WOFF, WOFF2 and EOT are derived from the TrueType font.',
    groups: [
      { title: 'Formats', fields: [{ path: 'output.formats', label: 'Formats', type: 'formats', wide: true }] },
      { title: 'Files', fields: [
        { path: 'output.dir', label: 'Output folder', type: 'dir', wide: true },
        { path: 'output.basename', label: 'File name', type: 'opt-text', placeholder: 'Family-Style', help: 'Without extension.' },
        { path: 'strict', label: 'Treat warnings as errors', type: 'bool', help: 'Stops the build on any warning, including the metadata review.' },
        { path: 'ignore', label: 'Ignored diagnostics', type: 'codes', placeholder: 'MF051, MF052', wide: true, help: 'Codes to silence: they are not shown and never stop a strict build. Warnings and notes only; errors always show.' },
      ] },
      { title: 'Version', fields: [BUMP_FIELD] },
      { title: 'Distribution package', fields: [
        { path: 'package.enabled', label: 'Also write a distribution package (.zip)', type: 'bool', wide: true, help: 'One zip in the output folder with every font (italics included) and web file, the license, a README and checksums, ready to hand out. The same build always gives the same zip.' },
        { path: 'package.name', label: 'Package name', type: 'opt-text', placeholder: 'Family-Version', help: 'Name of the zip and of the folder inside it, without extension.' },
        { path: 'package.license', label: 'License in the package', type: 'select', wide: true, options: PACKAGE_LICENSES,
          help: 'MyFonty includes the standard text; you are responsible for choosing the license and for the copyright line (Names & license). It does not give legal advice.' },
        { path: 'package.license_file', label: 'Use my own license file', type: 'file', wide: true, help: 'A text file included as LICENSE.txt instead of the built-in text.' },
        { path: 'package.extra', label: 'Extra files', type: 'files', wide: true, help: 'For example FONTLOG.txt or a credits file; placed at the top of the package.' },
        { path: 'package.readme', label: 'Write a README', type: 'bool', help: 'Styles, formats, how to install and use the font.' },
        { path: 'package.checksums', label: 'Write checksums', type: 'bool', help: 'CHECKSUMS.sha256, verifiable with sha256sum -c.' },
      ] },
    ],
  },
  {
    id: 'web', title: 'Web',
    blurb: 'Companion files for using the font on a website.',
    groups: [{ title: 'Stylesheet and specimen', fields: [
      { path: 'web.css', label: 'Write @font-face CSS', type: 'bool' },
      { path: 'web.specimen', label: 'Write specimen page', type: 'bool', help: 'A single HTML page showing every glyph.' },
      { path: 'web.font_display', label: 'font-display', type: 'select', help: 'How browsers behave while the font loads.', options: [
        { value: 'auto', label: 'auto' }, { value: 'block', label: 'block' }, { value: 'swap', label: 'swap' },
        { value: 'fallback', label: 'fallback' }, { value: 'optional', label: 'optional' },
      ] },
      { path: 'web.url_prefix', label: 'URL prefix', type: 'text', placeholder: 'Relative', help: 'For example /fonts/ when the files are served from another path.' },
      { path: 'web.unicode_range', label: 'Write unicode-range', type: 'bool', help: 'Lets browsers skip the file when no listed character is used.' },
    ] }],
  },
];

export const FORMATS = [
  { value: 'ttf', label: 'TTF', help: 'TrueType. Works everywhere; also the source for WOFF.' },
  { value: 'otf', label: 'OTF', help: 'CFF outlines. Keeps cubic curves.' },
  { value: 'woff', label: 'WOFF', help: 'Compressed web font.' },
  { value: 'woff2', label: 'WOFF2', help: 'Smaller web font; modern browsers.' },
  { value: 'eot', label: 'EOT', help: 'Legacy Internet Explorer.' },
  { value: 'svg', label: 'SVG', help: 'Legacy SVG font.' },
];

/** Per-glyph overrides (cfg.glyphs[stem]); field names are GlyphOverride's. */
export const GLYPH_FIELDS = [
  { key: 'ignore', label: 'Leave this file out', type: 'bool' },
  { key: 'unicode', label: 'Unicode', type: 'text', placeholder: 'U+0067, g or f_i', help: 'Forces the mapping. Use U+XXXX for characters that cannot be a file name.' },
  { key: 'name', label: 'Glyph name', type: 'text', placeholder: 'Automatic' },
  { key: 'align', label: 'Align', type: 'text', list: 'align-classes', placeholder: 'Automatic', help: 'Placement class for tight mode.' },
  { key: 'bottom', label: 'Bottom', type: 'number', step: 0.5, unit: 'SVG units', help: 'How far the ink sits below the baseline (positive is lower).' },
  { key: 'advance', label: 'Advance', type: 'number', int: true, min: 0, max: 65535, unit: 'units' },
  { key: 'lsb', label: 'Left bearing', type: 'number', int: true, min: -I16, max: I16, unit: 'units', bearing: true, help: 'Space before the ink. Empty is automatic.' },
  { key: 'rsb', label: 'Right bearing', type: 'number', int: true, min: -I16, max: I16, unit: 'units', bearing: true, help: 'Space after the ink. Empty is automatic.' },
  { key: 'scale', label: 'Scale', type: 'number', min: 0.01, max: 100, step: 0.01, unit: '×', help: 'Multiplies the global scale for this glyph.' },
];

/** Suggestions for `align` (docs/PLACEMENT.md section 4). The field accepts any value. */
export const ALIGN_CLASSES = ['baseline', 'round', 'top-xheight', 'top-cap', 'comma', 'semicolon', 'axis', 'underscore', 'span', 'center-cap'];

/** Build stages in the order core emits them. */
export const STAGES = [
  { id: 'scan', label: 'Scan' },
  { id: 'import', label: 'Import' },
  { id: 'build', label: 'Build' },
  { id: 'validate', label: 'Check' },
  { id: 'encode', label: 'Encode' },
  { id: 'write', label: 'Write' },
  { id: 'done', label: 'Done' },
];

export const SAMPLES = [
  { id: 'pangram', label: 'Pangram', text: 'Sphinx of black quartz, judge my vow.\nThe quick brown fox jumps over the lazy dog.' },
  { id: 'upper', label: 'Capitals', text: 'ABCDEFGHIJKLM\nNOPQRSTUVWXYZ' },
  { id: 'lower', label: 'Lowercase', text: 'abcdefghijklm\nnopqrstuvwxyz' },
  { id: 'digits', label: 'Digits', text: '0123456789\n! ? . , : ; @ # $ % & * + = ( ) [ ] { }' },
];

/** The key name-table fields reviewed at build time, shown at the top of the Build view. The
 *  field definitions (labels, help, types) are the Settings ones; only the selection lives here. */
export const METADATA_PATHS = [
  'names.family', 'names.subfamily', 'names.version', 'names.designer', 'names.vendor_id',
  'names.copyright', 'names.license_choice', 'names.license', 'names.license_url',
];

/** The Settings field definition for a Config path (`names.family`, `output.bump_version`, ...). */
export function findField(path) {
  for (const s of SECTIONS) for (const g of s.groups) for (const f of g.fields) if (f.path === path) return f;
  throw new Error(`schema.js: no field for ${path}`);
}
