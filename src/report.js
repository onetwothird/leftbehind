// Turns a comparison into a receipt for the terminal or Markdown.
import { SECTIONS } from './diff.js';

const SIGN = { added: '+', removed: '-', changed: '~' };

export function duration(from, to) {
  const seconds = Math.max(0, Math.round((new Date(to) - new Date(from)) / 1000));
  if (seconds < 60) return `${seconds} sec`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  if (minutes < 60 * 48) return `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
  return `${Math.round(minutes / 1440)} days`;
}

export function toText(result, { color = false } = {}) {
  const paint = (code, text) => (color ? `\u001b[${code}m${text}\u001b[0m` : text);
  const signColor = { added: 32, removed: 31, changed: 33 };
  const out = [paint(1, 'leftbehind') + paint(2, `  changes outside your project, over ${duration(result.from, result.to)}`), ''];
  if (!result.changes.length) out.push('Nothing left behind in the places checked.', '');
  for (const [section, title] of Object.entries(SECTIONS)) {
    const changes = result.changes.filter((change) => change.section === section);
    if (!changes.length) continue;
    out.push(paint(1, title));
    for (const change of changes) {
      out.push(`  ${paint(signColor[change.kind], SIGN[change.kind])} ${change.name}${change.detail ? paint(2, `  ${change.detail}`) : ''}`);
      if (change.private) out.push(paint(2, '      contents not shown: this file can hold secrets'));
      for (const line of change.lines) out.push(paint(2, `      + ${line}`));
      if (change.moreLines) out.push(paint(2, `      ...and ${change.moreLines} more`));
      if (change.warning) out.push(paint(33, `      ! ${change.warning}`));
    }
    out.push('');
  }
  const undo = result.changes.filter((change) => change.undo).map((change) => change.undo);
  if (undo.length) out.push(paint(1, 'To undo (check first, nothing was run)'), ...undo.map((command) => `  ${command}`), '');
  if (result.unchecked.length) {
    out.push(`Could not check: ${result.unchecked.map((name) => SECTIONS[name]).join(', ')}`, '');
  }
  if (result.changes.length) out.push(paint(2, 'Another program may have made some of these changes during the same time.'), '');
  return out.join('\n');
}

export function toMarkdown(result) {
  const code = (text) => {
    const fence = '`'.repeat(Math.max(0, ...(text.match(/`+/g) ?? []).map((run) => run.length)) + 1);
    return fence.length > 1 ? `${fence} ${text} ${fence}` : `\`${text}\``;
  };
  const out = [`### leftbehind: ${result.changes.length} ${result.changes.length === 1 ? 'change' : 'changes'} outside the project`, ''];
  for (const change of result.changes) {
    out.push(`- **${SECTIONS[change.section]}** ${change.kind}: ${code(change.name)}${change.detail ? ` (${change.detail})` : ''}${change.warning ? `. **Check:** ${change.warning}` : ''}`);
  }
  if (!result.changes.length) out.push('Nothing left behind in the places checked.');
  if (result.unchecked.length) out.push('', `Could not check: ${result.unchecked.map((name) => SECTIONS[name]).join(', ')}`);
  return out.join('\n') + '\n';
}
