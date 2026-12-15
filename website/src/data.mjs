import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';

const root = '..';
const read = path => readFileSync(`${root}/${path}`, 'utf8');
const isk = (...args) => execFileSync('cargo', ['run', '--quiet', '--locked', '--', ...args],
  { cwd: root, encoding: 'utf8' });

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
