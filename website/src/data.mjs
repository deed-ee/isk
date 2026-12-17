import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';

const root = '..';
const read = path => readFileSync(`${root}/${path}`, 'utf8');
const isk = (...args) => execFileSync('cargo', ['run', '--quiet', '--locked', '--', ...args],
  { cwd: root, encoding: 'utf8' });

// Rebuild the research index from published studies, never from draft logs.
const results = 'benchmarks/results';
export const reports = readdirSync(`${root}/${results}`, {withFileTypes: true})
  .filter(entry => entry.isDirectory() && /^\d{4}-\d\d-\d\d-/.test(entry.name))
  .flatMap(({name}) => {
    const path = `${results}/${name}/README.md`;
    if (!readdirSync(`${root}/${results}/${name}`).includes('README.md')) return [];
    const title = read(path).match(/^# (.+)$/m)?.[1] ?? name;
    return [{path, date: name.slice(0, 10), title: title.replace(/ [·—] \d{4}-\d\d-\d\d$/, '')}];
  }).sort((a,b) => b.date.localeCompare(a.date));

export const shippingStudy = `${results}/2026-12-15-shipping`;
export const orderStudy = `${results}/2026-12-17-orders`;
export const orderResults = ['orders-27b', 'orders-coder'].map(file => {
  const rows = read(`${orderStudy}/${file}.jsonl`).trim().split('\n').map(line => JSON.parse(line));
  const model = rows[0].model.name;
  const groups = ['full', 'context'].map(view => {
    const trials = rows.filter(r => r.candidate === view);
    if (new Set(trials.map(r => `${r.task.id}:${r.trial}`)).size !== 4 ||
        trials.length !== 4 || trials.some(r => !r.outcome.completed || r.model.name !== model))
      throw Error(`Incomplete order results for ${model}`);
    return {view, passed: trials.filter(r => r.outcome.tests_passed).length, count: trials.length,
      retries: trials.reduce((sum,r) => sum + r.measurements.correction_iterations, 0)};
  });
  return {model: model.split('/').at(-1), groups};
});
const orders = 'showcase/orders';
export const cartStudy = `${results}/2026-12-17-carts`;
export const timings = read(`${cartStudy}/timings.jsonl`).trim().split('\n').map(line => {
  const {lines, scalar, batch} = JSON.parse(line);
  const median = ({samples_ns}) => {
    if (samples_ns.length !== 20) throw Error('Incomplete cart timing series');
    const sorted = [...samples_ns].sort((a,b) => a-b);
    return ((sorted[9]+sorted[10])/2e6).toFixed(2);
  };
  return {lines, serial: median(scalar), batch: median(batch)};
});
const verified = JSON.parse(isk('verify', orders));
export const orderExamples = read(`${orderStudy}/reference.jsonl`).trim().split('\n').map(line => {
  const {target, result, candidate} = JSON.parse(line);
  const context = JSON.parse(isk('context', orders, target));
  if (!verified.ok || result !== 'pass') throw Error(`Failed order check: ${target}`);
  return {target, candidate, original: context.definition.source, tests: context.tests,
    callers: context.callers, operations: Object.keys(context.operations)};
});
export const quoteRules = JSON.parse(read('showcase/shipping/quote.rules.json')).rules;
export const quoteChecks = JSON.parse(isk('service-test', 'showcase/shipping',
  'showcase/shipping/quote.rules.json')).cases;
const shippingTrials = readdirSync(`${root}/${shippingStudy}`).filter(file => file.endsWith('.jsonl'))
  .flatMap(file => read(`${shippingStudy}/${file}`).trim().split('\n').map(line => JSON.parse(line)));
const groups = new Map();
for (const row of shippingTrials) {
  const {version} = row.benchmark;
  if (row.benchmark.name !== 'shipping-maintenance' || !row.outcome.completed ||
      typeof row.outcome.tests_passed !== 'boolean' ||
      !Number.isInteger(row.measurements.correction_iterations)) throw Error('Invalid shipping trial');
  const key = JSON.stringify([row.model.name, row.task.id, row.candidate, row.trial]);
  if (!groups.has(key)) groups.set(key, new Map());
  if (groups.get(key).has(version)) throw Error(`Duplicate shipping trial: ${key}`);
  groups.get(key).set(version, row);
}
if (groups.size !== 32) throw Error('Expected 2 models × 2 tasks × 4 views × 2 repetitions');
for (const [key, runs] of groups) {
  if (!runs.has('1') || !runs.has('2') || !runs.has('3') ||
      runs.get('2').model.configuration.max_tokens !== runs.get('3').model.configuration.max_tokens)
    throw Error(`Unmatched shipping trial: ${key}`);
}
export const shipping = {
  total: shippingTrials.length,
  arms: [['3', 'Original task'], ['2', 'Explicit rules and calls']].map(([version, label]) => {
    const rows = [...groups.values()].map(group => group.get(version));
    return { label, count: rows.length, passed: rows.filter(r => r.outcome.tests_passed).length,
      corrections: rows.reduce((sum,r) => sum + r.measurements.correction_iterations, 0) };
  })
};
export const examples = [
  ['parcel', 'rate_band', 'weight_tier'],
  ['factorial', 'factorial', 'fact'],
  ['coprime', 'gcd', 'divisor'],
].map(([file, name, replacement]) => {
  const path = file === 'parcel' ? 'benchmarks/controller-trials/parcel.isk' : `examples/${file}.isk`;
  const inspect = (source, info) => {
    const { function: fn, calls } = JSON.parse(info);
    const ranges = [fn.declaration, ...calls].sort((a,b) => a.start - b.start);
    // CLI offsets count UTF-8 bytes, not JS string indices.
    const bytes = Buffer.from(source);
    let cursor = 0;
    const pieces = [];
    for (const {start, end} of ranges) {
      if (bytes.toString('utf8', start, end) !== fn.name) throw Error(`Invalid span in ${path}`);
      pieces.push(bytes.toString('utf8', cursor, start), fn.name);
      cursor = end;
    }
    pieces.push(bytes.toString('utf8', cursor));
    return { fn, calls, pieces };
  };
  const { fn, calls, pieces } = inspect(read(path), isk('inspect', path, name, '--json'));
  const preview = isk('rename', path, name, replacement);
  const renamed = pieces.map((piece, i) => i % 2 ? replacement : piece);
  if (renamed.join('') !== preview) throw Error(`Rename and inspection disagree: ${path}`);
  // Show matching lines from the full fixture, including unmodified bindings.
  const display = parts => {
    if (file !== 'parcel') return parts.map((text, i) => ({text, highlight: Boolean(i % 2)}));
    const lines = [[]];
    parts.forEach((part, i) => part.split('\n').forEach((text, j) => {
      if (j) lines.push([]);
      lines.at(-1).push({text, highlight: Boolean(i % 2)});
    }));
    return lines.flatMap((line, i) => {
      if (!line.some(piece => piece.highlight || piece.text.includes(name))) return [];
      return [{text:`${i+1}  `}, ...line, {text:'\n'}];
    });
  };
  return { file, fn, calls, pieces: display(pieces), renamed: display(renamed), replacement };
});

export const study = 'benchmarks/results/2026-11-22-parcel';
const trials = read(`${study}/results.jsonl`).trim().split('\n').map(line => JSON.parse(line));
export const arms = ['text', 'semantic'].map(candidate => {
  const rows = trials.filter(row => row.candidate === candidate);
  const trial = rows.find(row => row.trial === 1).measurements;
  const log = execFileSync('tar', ['xOf', `${study}/evidence.tar.gz`, `parcel-${candidate}-1/turns.jsonl`],
    {cwd: root, encoding: 'utf8'});
  const steps = log.trim().split('\n').flatMap(line => JSON.parse(JSON.parse(line).response));
  if (steps.length !== trial.tool_calls) throw Error(`Incomplete ${candidate} replay`);
  const parcel = read('benchmarks/controller-trials/parcel.isk');
  const actions = steps.map(([action, before]) => {
    if (action !== 'replace') return {action};
    const offset = parcel.indexOf(before);
    if (offset < 0 || offset !== parcel.lastIndexOf(before)) throw Error('Ambiguous replay edit');
    const line = parcel.slice(0, offset).split('\n').length;
    const scope = parcel.slice(0, offset + before.length).split('fn ').at(-1).split('(')[0];
    return {action, line, scope};
  });
  const median = metric => {
    const values = rows.map(row => metric(row.measurements)).sort((a,b) => a-b);
    const mid = Math.floor(values.length / 2);
    return (values[mid] + values[Math.floor((values.length-1)/2)]) / 2;
  };
  return {
    label: candidate === 'text' ? 'Text + search' : 'With semantic tools',
    replay: {steps: actions, tokens: trial.input_tokens + trial.output_tokens},
    tokens: median(m => m.input_tokens + m.output_tokens),
    seconds: (median(m => m.wall_time_ms) / 1000).toFixed(1),
    actions: median(m => m.tool_calls),
    passed: rows.filter(row => row.outcome.tests_passed).length,
    count: rows.length
  };
});
