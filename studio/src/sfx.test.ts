import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { chooseVoice, decodePcm, effectFor, idFor, playedRate, readBank, writeBank, type VoiceState } from './sfx';

describe('sfx.json', () => {
  it('is written back as the kit writes it', () => {
    for (const example of ['music', 'schach', 'steinschlag']) {
      const text = readFileSync(new URL(`../../examples/${example}/assets/sfx/sfx.json`, import.meta.url), 'utf8');
      expect(writeBank(readBank(text)), example).toBe(text);
    }
  });

  it('gets the build’s defaults for what is missing', () => {
    const bank = readBank('{ "sounds": [ { "id": "a", "samples": [ { "file": "a.wav" } ] }, { "id": "b" } ] }');
    expect(bank.voices).toBe(1);
    expect(bank.sounds[0].samples[0]).toEqual({ file: 'a.wav', active: false, rate: 16000, treble: 0, gain: 0, trim: true, volume: 100 });
    expect(bank.sounds[1].samples).toEqual([]);
    expect(writeBank(bank)).toContain('{ "id": "b", "priority": 0, "samples": [] }');
  });

  it('is refused when it is no object', () => {
    expect(() => readBank('[1]')).toThrow(/one object/);
    expect(() => readBank('{')).toThrow();
  });
});

describe('the lab’s rules', () => {
  it('makes ids from file names', () => {
    expect(idFor('Big Jump.wav', new Set())).toBe('big_jump');
    expect(idFor('1up.wav', new Set())).toBe('sfx_1up');
    expect(idFor('jump.wav', new Set(['jump', 'jump_2']))).toBe('jump_3');
    expect(effectFor('coin.wav', new Set()).samples[0]).toMatchObject({ file: 'coin.wav', active: true, rate: 16000 });
  });

  it('plays at the pitch register’s rate', () => {
    expect(playedRate(32000)).toBe(32000);
    expect(playedRate(22050)).toBe(22046.875);    // pitch 2822
  });

  it('decodes the server’s samples', () => {
    // 1, -2, 32767 as 16-bit little end first: 01 00 FE FF FF 7F
    expect(Array.from(decodePcm(btoa(String.fromCharCode(1, 0, 0xfe, 0xff, 0xff, 0x7f))))).toEqual([1, -2, 32767]);
  });

  it('chooses voices as sdevkit_sfx_play does', () => {
    const free = (): VoiceState[] => Array.from({ length: 8 }, () => ({ end: 0, priority: 0, start: 0, effect: -1 }));
    const v = free();
    expect(chooseVoice(v, 2, 0, 10)).toBe(6);
    v[6] = { end: 50, priority: 1, start: 10, effect: 0 };
    expect(chooseVoice(v, 2, 0, 11)).toBe(7);
    v[7] = { end: 50, priority: 2, start: 11, effect: 1 };
    expect(chooseVoice(v, 2, 0, 12)).toBe(-1);              // both busy with more important effects
    expect(chooseVoice(v, 2, 1, 12)).toBe(6);               // the one of its own priority
    v[7] = { end: 50, priority: 1, start: 5, effect: 1 };
    expect(chooseVoice(v, 2, 1, 12)).toBe(7);               // the older of equal priority
  });
});
