import { Marked } from 'marked';
import type { Route } from './tree';

/** A place in the manual: a page (file stem) and optionally a heading on it. */
export interface HelpPlace {
  page: string;
  heading?: string | null;
}

/** The manual page for each screen. */
export function helpFor(route: Route): HelpPlace {
  switch (route.kind) {
    case 'home':
      return { page: 'getting-started' };
    case 'customer':
      return { page: 'customers-and-contacts', heading: 'Customers' };
    case 'contacts':
      return { page: 'customers-and-contacts', heading: 'Contacts' };
    case 'series':
    case 'dashboard':
    case 'meetings':
      return { page: 'series-and-one-offs' };
    case 'meeting':
      return { page: 'running-a-meeting' };
    case 'report':
      return { page: 'minutes-and-sending' };
    case 'settings':
      return { page: 'settings' };
  }
}

/** A heading's anchor, as the website makes it (scripts/build-manual.mjs). */
export function slug(text: string): string {
  return text
    .toLowerCase()
    .replace(/[^a-z0-9\s-]/g, '')
    .trim()
    .replace(/\s+/g, '-');
}

const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

/** Plain text of rendered inline HTML, as a heading reads on screen. */
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, '')
    .replace(/&amp;/g, '&')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'");

/**
 * A manual page as HTML for the Help panel. Headings carry their text in
 * `data-heading`; links to other pages carry `data-page` (and `data-anchor`),
 * and web links `data-external`, so the panel handles clicks itself.
 * The markdown is the app's own manual, built in, never user content.
 */
export function renderManual(md: string): string {
  const marked = new Marked({ gfm: true });
  marked.use({
    renderer: {
      heading({ tokens, depth }) {
        const html = this.parser.parseInline(tokens);
        return `<h${depth} data-heading="${esc(textOf(html))}">${html}</h${depth}>\n`;
      },
      link({ href, tokens }) {
        const text = this.parser.parseInline(tokens);
        if (/^[a-z]+:/i.test(href)) return `<a href="${esc(href)}" data-external="${esc(href)}">${text}</a>`;
        const [file = '', anchor = ''] = href.split('#');
        const page = file ? file.replace(/^.*\//, '').replace(/\.md$/, '') : '';
        return `<a href="#" data-page="${esc(page)}" data-anchor="${esc(anchor)}">${text}</a>`;
      },
      // Images in the manual point at the website, which the app doesn't load.
      image({ text }) {
        return text ? `<em>${esc(text)}</em>` : '';
      },
    },
  });
  return marked.parse(md, { async: false });
}
