// The Weights settings section: base weight note, extra masters, extra instances.
// Edits go straight into `state.cfg` (masters / instances) and mark the project edited.
import { state, on } from './state.js';
import { h, basename } from './ui.js';
import { pickFolder } from './api.js';
import { PRESETS, WEIGHT_MIN, WEIGHT_MAX, baseName, nextMaster, validateWeights, presetFor, wantsAuto, effectiveCfg, autoFamilyKnown, autoPlan, describePlan, useDetectedWeight } from './weights.js';

let ctx;
let host;
let seq = 0;

/** @param {{edited(kind: string, path?: string): void, openSettings(id: string): void}} context */
export function weightsEditor(context) {
  ctx = context;
  host = h('div', { class: 'weights-editor' });
  paint();
  // The automatic weights arrive from the backend after the checkbox or the base weight changes.
  // Never repaint while a row is being typed in (it would drop the focus).
  on('cfg-changed', () => { if (host?.isConnected && !host.contains(document.activeElement)) paint(); });
  return host;
}

const changed = (path) => ctx.edited('config', path);

function paint() {
  const cfg = state.cfg;
  const v = validateWeights(cfg);
  host.replaceChildren(
    baseCard(cfg),
    planCard(cfg),
    mastersCard(cfg, v),
    instancesCard(cfg, v),
    h('p', { class: 'help err weights-general', role: 'alert', text: v.general.join(' ') }));
}

/** Re-check and show the messages without rebuilding the rows (keeps focus while typing). */
function recheck() {
  const v = validateWeights(state.cfg);
  host.querySelectorAll('[data-err]').forEach((p) => {
    const [kind, i] = p.dataset.err.split(':');
    p.textContent = (kind === 'm' ? v.masters : v.instances)[Number(i)] ?? '';
  });
  const gen = host.querySelector('.weights-general');
  if (gen) gen.textContent = v.general.join(' ');
}

function baseCard(cfg) {
  return h('section', { class: 'group weights-card', 'aria-labelledby': 'w-base-h' },
    h('h3', { class: 'weights-h', id: 'w-base-h', text: 'Base weight' }),
    h('p', { class: 'weights-note' },
      'Your SVG folder is the base: ', h('strong', { text: `${baseName(cfg)} (weight ${cfg.style.weight})` }), '. ',
      h('button', { type: 'button', class: 'btn btn-quiet btn-sm', onclick: () => ctx.openSettings('style'), text: 'Change weight' })),
    h('p', { class: 'help', text: 'The base is read-only here. Every extra weight below is measured against it, so draw it with the same file names in each folder.' }));
}

// ---- masters --------------------------------------------------------------------------------------

function mastersCard(cfg, v) {
  const list = h('ol', { class: 'master-list', 'aria-label': 'Extra weights' });
  cfg.masters.forEach((m, i) => list.append(masterRow(cfg, m, i, v.masters[i])));
  return h('section', { class: 'group weights-card', 'aria-labelledby': 'w-masters-h' },
    h('h3', { class: 'weights-h', id: 'w-masters-h', text: 'Extra weights' }),
    h('p', { class: 'help', text: 'Add a weight, then say where it comes from: a folder of SVGs you drew for that weight (same file names as the base), or let MyFonty make it from the base.' }),
    cfg.masters.length ? list : autoNote(cfg),
    h('div', { class: 'weights-actions' },
      h('button', { type: 'button', class: 'btn', onclick: () => { cfg.masters.push(nextMaster(cfg)); changed('masters'); paint(); }, text: 'Add a weight' })));
}

/** What the core measured: the detected weight, a warning when it disagrees with `style.weight`, what is made and what is not (and why). */
function planCard(cfg) {
  const d = describePlan(autoPlan(cfg));
  if (!wantsAuto(cfg) || !(d.detected || d.unknown || d.made.length)) return h('div', { class: 'plan-card' });
  const kids = [];
  if (d.detected) kids.push(h('p', { class: 'help plan-detected', text: d.detected }));
  if (d.unknown) kids.push(h('p', { class: 'help plan-unknown', text: d.unknown }));
  if (d.warning) {
    kids.push(h('p', { class: 'help err plan-warning', role: 'status', text: d.warning }));
    if (d.canUseDetected) {
      kids.push(h('button', { type: 'button', class: 'btn', text: 'Use detected weight', onclick: () => {
        const next = useDetectedWeight(cfg, autoPlan(cfg));
        cfg.style.weight = next.style.weight;
        changed('style.weight'); paint();
      } }));
    }
  }
  if (d.dropped.length) {
    kids.push(h('p', { class: 'help', text: 'Not made, because this design cannot take them cleanly:' }),
      h('ul', { class: 'plan-dropped' }, ...d.dropped.map((x) => h('li', { text: `${x.name} ${x.weight}: ${x.reason}` }))));
  }
  return h('div', { class: 'plan-card' }, ...kids);
}

/** What an empty list means: a single style, or the automatic standard weights (listed, with a way to edit them). */
function autoNote(cfg) {
  if (!wantsAuto(cfg)) return h('p', { class: 'empty-note', text: 'No extra weights: this builds a single-style font.' });
  const eff = effectiveCfg(cfg);
  const all = [...eff.masters.map((m) => ({ ...m, how: 'synthesized' })), ...(eff.instances ?? []).map((i) => ({ ...i, how: 'interpolated' }))]
    .sort((a, b) => a.weight - b.weight);
  const list = autoFamilyKnown(cfg) && all.length
    ? h('ul', { class: 'auto-weights', 'aria-label': 'Weights made automatically' }, ...all.map((w) => h('li', { text: `${w.name} ${w.weight} (${w.how})` })))
    : h('p', { class: 'help', text: 'Working out the weights…' });
  return h('div', { class: 'auto-note' },
    h('p', { class: 'empty-note', text: `Making the standard weights automatically, around your base weight (${baseName(cfg)} ${cfg.style.weight}).` }),
    list,
    h('button', { type: 'button', class: 'btn', disabled: !(autoFamilyKnown(cfg) && all.length),
      title: 'Copy these weights into the list below so you can rename, remove or point them at folders you drew',
      onclick: () => {
        cfg.masters = eff.masters.map((m) => structuredClone(m));
        cfg.instances = (eff.instances ?? []).map((i) => structuredClone(i));
        cfg.synthesis.auto_weights = false;
        changed('masters'); paint();
      }, text: 'Edit these weights' }));
}

function masterRow(cfg, m, i, problem) {
  const id = `w-m${i}-${++seq}`;
  const folder = m.dir != null;
  const name = h('input', { type: 'text', id: `${id}-n`, value: m.name, autocomplete: 'off', spellcheck: false, placeholder: 'Bold',
    oninput: (e) => { m.name = e.target.value; changed(`masters.${i}.name`); recheck(); } });
  const weight = h('input', { type: 'number', id: `${id}-w`, min: WEIGHT_MIN, max: WEIGHT_MAX, step: 1, value: m.weight, inputMode: 'numeric',
    oninput: (e) => { const n = Math.round(Number(e.target.value)); m.weight = Number.isFinite(n) && e.target.value !== '' ? n : NaN; preset.value = String(presetFor(m.weight)?.weight ?? ''); changed(`masters.${i}.weight`); recheck(); } });
  const preset = h('select', { id: `${id}-p`, 'aria-label': 'Preset weight',
    onchange: (e) => {
      const p = PRESETS.find((x) => String(x.weight) === e.target.value);
      if (!p) return;
      // The name follows the preset unless the designer typed their own.
      const wasPreset = !m.name.trim() || PRESETS.some((x) => x.name === m.name);
      m.weight = p.weight; weight.value = String(p.weight);
      if (wasPreset) { m.name = p.name; name.value = p.name; }
      changed(`masters.${i}`); recheck();
    } },
  h('option', { value: '', text: 'Presets…' }), PRESETS.map((p) => h('option', { value: String(p.weight), text: `${p.name} ${p.weight}`, selected: p.weight === m.weight })));
  const source = h('div', { class: 'seg', role: 'group', 'aria-label': `Source of ${m.name || 'this weight'}` },
    segBtn('Synthesize from the base', !folder, () => { m.dir = null; changed(`masters.${i}.dir`); paint(); }),
    segBtn('Folder of SVGs', folder, () => { if (m.dir == null) { m.dir = ''; m.grow = null; } changed(`masters.${i}.dir`); paint(); }));
  const body = folder ? folderField(m, i, id) : growField(m, i, id);
  return h('li', { class: 'master-row' },
    h('div', { class: 'master-main' },
      h('div', { class: 'field' }, h('label', { for: `${id}-n`, text: 'Name' }), name),
      h('div', { class: 'field' }, h('label', { for: `${id}-w`, text: 'Weight' }), h('div', { class: 'weight-pick' }, weight, preset)),
      h('button', { type: 'button', class: 'btn btn-quiet btn-sm master-remove', 'aria-label': `Remove ${m.name || 'this weight'}`, text: 'Remove',
        onclick: () => { cfg.masters.splice(i, 1); changed('masters'); paint(); } })),
    h('div', { class: 'master-source' }, h('span', { class: 'lbl', text: 'Where it comes from' }), source),
    body,
    h('p', { class: 'help err', role: 'alert', 'data-err': `m:${i}`, text: problem ?? '' }));
}

const segBtn = (label, pressed, onclick) => h('button', { type: 'button', class: 'seg-btn', 'aria-pressed': String(pressed), onclick, text: label });

function folderField(m, i, id) {
  const input = h('input', { type: 'text', id: `${id}-d`, value: m.dir ?? '', autocomplete: 'off', spellcheck: false, placeholder: 'Folder with the SVGs for this weight', 'aria-describedby': `${id}-dh`,
    oninput: (e) => { m.dir = e.target.value; changed(`masters.${i}.dir`); recheck(); } });
  const browse = h('button', { type: 'button', class: 'btn', text: 'Choose…', onclick: async () => {
    // The dialog opens next to the base folder; picking here is what lets the app show the folder in your file manager.
    const dir = await pickFolder(`Folder of SVGs for ${m.name || 'this weight'}`, state.cfg.input.dir).catch(() => null);
    if (dir) { input.value = dir; m.dir = dir; changed(`masters.${i}.dir`); recheck(); }
  } });
  return h('div', { class: 'field wide' }, h('label', { for: `${id}-d`, text: 'Folder' }), h('div', { class: 'dir-row' }, input, browse),
    h('p', { class: 'help', id: `${id}-dh`, text: m.dir ? `${basename(m.dir) || m.dir}: glyphs with the same file name as the base are matched; a missing or mismatched file keeps the base shape for this weight (see Glyphs, Files and mapping).` : 'Use the same file names as the base folder (A.svg, U+0061.svg, …).' }));
}

function growField(m, i, id) {
  const input = h('input', { type: 'number', id: `${id}-g`, step: 1, value: m.grow ?? '', placeholder: 'Automatic', inputMode: 'decimal', 'aria-describedby': `${id}-gh`,
    oninput: (e) => { m.grow = e.target.value === '' ? null : Number(e.target.value); changed(`masters.${i}.grow`); recheck(); } });
  return h('div', { class: 'field' }, h('label', { for: `${id}-g` }, 'Growth per side ', h('span', { class: 'unit', text: 'units' })), input,
    h('p', { class: 'help', id: `${id}-gh`, text: 'Leave empty to let MyFonty pick it from the weight difference. A number overrides it: positive makes strokes heavier, negative lighter (font units added to each side of every stroke).' }));
}

// ---- instances ------------------------------------------------------------------------------------

function instancesCard(cfg, v) {
  const list = h('ol', { class: 'master-list', 'aria-label': 'Extra instances' });
  cfg.instances.forEach((x, i) => list.append(instanceRow(cfg, x, i, v.instances[i])));
  return h('section', { class: 'group weights-card', 'aria-labelledby': 'w-inst-h' },
    h('h3', { class: 'weights-h', id: 'w-inst-h', text: 'Extra instances' }),
    h('p', { class: 'help', text: 'Named styles between your weights, such as Medium at 500. They are computed from the weights above and written as their own font files.' }),
    cfg.instances.length ? list : h('p', { class: 'empty-note', text: 'No extra instances.' }),
    h('div', { class: 'weights-actions' },
      h('button', { type: 'button', class: 'btn', disabled: !cfg.masters.length, title: cfg.masters.length ? '' : 'Add an extra weight first',
        onclick: () => { cfg.instances.push({ name: '', weight: Math.round((cfg.style.weight + (cfg.masters[0]?.weight ?? cfg.style.weight)) / 2) }); changed('instances'); paint(); }, text: 'Add an instance' })));
}

function instanceRow(cfg, x, i, problem) {
  const id = `w-i${i}-${++seq}`;
  return h('li', { class: 'master-row' },
    h('div', { class: 'master-main' },
      h('div', { class: 'field' }, h('label', { for: `${id}-n`, text: 'Name' }),
        h('input', { type: 'text', id: `${id}-n`, value: x.name, autocomplete: 'off', spellcheck: false, placeholder: 'Medium', oninput: (e) => { x.name = e.target.value; changed(`instances.${i}.name`); recheck(); } })),
      h('div', { class: 'field' }, h('label', { for: `${id}-w`, text: 'Weight' }),
        h('input', { type: 'number', id: `${id}-w`, min: WEIGHT_MIN, max: WEIGHT_MAX, step: 1, value: x.weight, inputMode: 'numeric',
          oninput: (e) => { const n = Math.round(Number(e.target.value)); x.weight = e.target.value !== '' && Number.isFinite(n) ? n : NaN; changed(`instances.${i}.weight`); recheck(); } })),
      h('button', { type: 'button', class: 'btn btn-quiet btn-sm master-remove', 'aria-label': `Remove ${x.name || 'this instance'}`, text: 'Remove',
        onclick: () => { cfg.instances.splice(i, 1); changed('instances'); paint(); } })),
    h('p', { class: 'help err', role: 'alert', 'data-err': `i:${i}`, text: problem ?? '' }));
}
