import { describe, expect, it } from 'vitest';
import { helpFor, renderManual, slug } from './help';

describe('help', () => {
  it('opens each screen at its manual page', () => {
    expect(helpFor({ kind: 'meeting', meetingId: 'm' }).page).toBe('running-a-meeting');
    expect(helpFor({ kind: 'report', meetingId: 'm' }).page).toBe('minutes-and-sending');
    expect(helpFor({ kind: 'contacts', customerId: 'c' })).toEqual({ page: 'customers-and-contacts', heading: 'Contacts' });
  });

  it('marks headings and links so the panel can handle them', () => {
    const html = renderManual('## The `T` key\n\nSee [sending](minutes-and-sending.md#action-items), [below](#the-t-key) and [the site](https://example.com).');
    expect(html).toContain('<h2 data-heading="The T key">');
    expect(html).toContain('data-page="minutes-and-sending" data-anchor="action-items"');
    expect(html).toContain('data-page="" data-anchor="the-t-key"');
    expect(html).toContain('data-external="https://example.com"');
    expect(slug('The T key')).toBe('the-t-key');
  });
});
