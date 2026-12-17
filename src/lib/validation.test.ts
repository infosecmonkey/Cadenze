import { describe, expect, it } from 'vitest';
import { isValidEmail, isValidShortCode, normalizeShortCode, suggestShortCode } from './validation';

describe('short codes', () => {
  it('normalizes to uppercase letters and digits', () => {
    expect(normalizeShortCode('ac-me 2')).toBe('ACME2');
    expect(normalizeShortCode('abcdefghijklmn')).toBe('ABCDEFGHIJ');
  });

  it('validates length and charset', () => {
    expect(isValidShortCode('ACME')).toBe(true);
    expect(isValidShortCode('A')).toBe(false);
    expect(isValidShortCode('acme')).toBe(false);
  });

  it('suggests codes from names', () => {
    expect(suggestShortCode('Acme Logistics')).toBe('ACME');
    expect(suggestShortCode('The Globex Corporation')).toBe('GLOBEX');
    expect(suggestShortCode('Initech')).toBe('INIT');
    expect(suggestShortCode('Northwind Regional Health Partners')).toBe('NRHP');
    expect(suggestShortCode('')).toBe('');
  });
});

describe('emails', () => {
  it('accepts empty and plausible addresses', () => {
    expect(isValidEmail('')).toBe(true);
    expect(isValidEmail('dana@acme.example')).toBe(true);
  });

  it('rejects malformed addresses', () => {
    expect(isValidEmail('dana')).toBe(false);
    expect(isValidEmail('dana@acme')).toBe(false);
    expect(isValidEmail('da na@acme.example')).toBe(false);
    expect(isValidEmail('dana@.example')).toBe(false);
  });
});
