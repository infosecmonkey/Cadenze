// Build the user manual (docs/manual/*.md) into static HTML pages for the
// website. Output goes to website/manual/ and uses the site's own stylesheets
// (website/assets/style.css and manual.css). No scripts and no inline styles,
// so a strict Content-Security-Policy keeps working.
//
// Usage: npm run site   (or: node scripts/build-manual.mjs [site-dir])

import { readFileSync, writeFileSync, mkdirSync, readdirSync, rmSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Marked, Renderer } from 'marked';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const src = join(root, 'docs', 'manual');
const site = process.argv[2] ?? join(root, 'website');
const out = join(site, 'manual');
const version = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8')).version;
const REPO = 'https://github.com/infosecmonkey/Cadenze';

const esc = (s) =>
  s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
const slug = (s) =>
  s
    .toLowerCase()
    .replace(/<[^>]+>/g, '')
    .replace(/&[a-z]+;/g, '')
    .replace(/[^a-z0-9\s-]/g, '')
    .trim()
    .replace(/\s+/g, '-');

// Sidebar, in order: [group, [[file stem, title], ...]].
const SECTIONS = [
  [
    'Start here',
    [
      ['README', 'Overview'],
      ['installing', 'Installing and updating'],
      ['getting-started', 'Getting started'],
    ],
  ],
  [
    'Meetings',
    [
      ['customers-and-contacts', 'Customers and contacts'],
      ['series-and-one-offs', 'Series and one-off meetings'],
      ['running-a-meeting', 'Running a meeting'],
      ['tasks-notes-decisions', 'Tasks, notes and decisions'],
    ],
  ],
  [
    'After the meeting',
    [
      ['recording-and-transcripts', 'Recording and transcripts'],
      ['ai-summaries', 'AI summaries'],
      ['minutes-and-sending', 'Minutes and sending'],
    ],
  ],
  [
    'Your data',
    [
      ['backups-and-sharing', 'Backups, handoff and CSV'],
      ['sync', 'Sync between your Macs'],
      ['settings', 'Settings'],
      ['privacy', 'Privacy and data'],
    ],
  ],
  [
    'Help',
    [
      ['keyboard', 'Keyboard shortcuts'],
      ['troubleshooting', 'Troubleshooting and FAQ'],
    ],
  ],
];

const outName = (stem) => (stem === 'README' ? 'index.html' : `${stem}.html`);

function render(md) {
  const marked = new Marked({ gfm: true });
  marked.use({
    renderer: {
      heading({ tokens, depth }) {
        const text = this.parser.parseInline(tokens);
        const id = slug(text);
        return depth === 1
          ? `<h1>${text}</h1>\n`
          : `<h${depth} id="${id}"><a class="anchor" href="#${id}">${text}</a></h${depth}>\n`;
      },
      link({ href, title, tokens }) {
        const text = this.parser.parseInline(tokens);
        const external = /^[a-z]+:/i.test(href);
        const url = external
          ? href
          : href.replace(/(^|\/)README\.md(#|$)/, '$1index.html$2').replace(/\.md(#|$)/, '.html$1');
        const t = title ? ` title="${esc(title)}"` : '';
        const rel = external ? ' rel="noopener"' : '';
        return `<a href="${esc(url)}"${t}${rel}>${text}</a>`;
      },
      table(token) {
        // Wide tables scroll instead of widening the page.
        return `<div class="table-wrap">${Renderer.prototype.table.call(this, token)}</div>`;
      },
    },
  });
  return marked.parse(md);
}

function sidebar(current) {
  let html = '<nav class="m-side" id="contents" aria-label="Manual">';
  for (const [group, pages] of SECTIONS) {
    html += `<div class="m-group">${esc(group)}</div><ul>`;
    for (const [stem, title] of pages) {
      const cur = stem === current ? ' aria-current="page"' : '';
      html += `<li><a href="${outName(stem)}"${cur}>${esc(title)}</a></li>`;
    }
    html += '</ul>';
  }
  return html + '</nav>';
}

function pager(current) {
  const flat = SECTIONS.flatMap(([, pages]) => pages);
  const i = flat.findIndex(([stem]) => stem === current);
  const prev = flat[i - 1];
  const next = flat[i + 1];
  if (!prev && !next) return '';
  const link = (p, cls, label) =>
    p
      ? `<a class="${cls}" href="${outName(p[0])}"><span>${label}</span>${esc(p[1])}</a>`
      : '<span></span>';
  return `<nav class="m-pager" aria-label="Previous and next page">${link(prev, 'prev', 'Previous')}${link(next, 'next', 'Next')}</nav>`;
}

function page(stem, md) {
  const title = (md.match(/^#\s+(.+)$/m)?.[1] ?? 'Manual').replace(/[*`]/g, '');
  const descr = (md.match(/^>\s+(.+)$/m)?.[1] ?? 'Cadenze user manual.').replace(/[*`[\]]/g, '');
  return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${esc(title)} | Cadenze Manual</title>
  <meta name="description" content="${esc(descr)}">
  <link rel="canonical" href="https://www.cadenze-meet.com/manual/${outName(stem)}">
  <meta name="theme-color" content="#08132D">
  <link rel="icon" href="../assets/brand/favicon.svg" type="image/svg+xml">
  <link rel="icon" href="../assets/brand/favicon-32.png" type="image/png" sizes="32x32">
  <link rel="apple-touch-icon" href="../assets/brand/apple-touch-icon.png">
  <link rel="stylesheet" href="../assets/style.css">
  <link rel="stylesheet" href="../assets/manual.css">
</head>
<body class="manual">
<header class="nav">
  <div class="wrap nav-inner">
    <a class="brand" href="../index.html" aria-label="Cadenze home">
      <img src="../assets/brand/logo-dark.svg" alt="Cadenze" width="148" height="48">
    </a>
    <nav class="m-top">
      <a href="index.html">Manual</a>
      <a href="../index.html#download">Download</a>
      <a class="btn btn-ghost btn-sm" href="${REPO}" rel="noopener">GitHub</a>
    </nav>
  </div>
</header>
<div class="wrap m-layout">
  ${sidebar(stem)}
  <main class="m-doc">
<a class="m-jump" href="#contents">Contents</a>
${render(md)}
${pager(stem)}
  </main>
</div>
<footer class="footer">
  <div class="wrap copyright">Cadenze manual for version ${esc(version)} &middot; <a href="../index.html">cadenze-meet.com</a> &middot; <a href="${REPO}/blob/main/LICENSE" rel="noopener">MIT license</a></div>
</footer>
</body>
</html>
`;
}

const listed = SECTIONS.flatMap(([, pages]) => pages.map(([stem]) => stem));
const onDisk = readdirSync(src)
  .filter((f) => f.endsWith('.md'))
  .map((f) => f.replace(/\.md$/, ''));
const missing = listed.filter((s) => !onDisk.includes(s));
const unlisted = onDisk.filter((s) => !listed.includes(s));
if (missing.length || unlisted.length) {
  console.error(`manual pages out of step: missing ${missing.join(', ') || 'none'}; not in the sidebar ${unlisted.join(', ') || 'none'}`);
  process.exit(1);
}

rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
for (const stem of listed) {
  writeFileSync(join(out, outName(stem)), page(stem, readFileSync(join(src, `${stem}.md`), 'utf8')));
}
console.log(`wrote ${listed.length} pages to ${out}`);
