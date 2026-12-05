import { describe, expect, it } from 'vitest';
import { detectPlatform, downloadPlatformFor } from './platform-data';

describe('downloadPlatformFor', () => {
  const soundcloud = 'https://soundcloud.com/artist/track';

  it('uses OrpheusDL when the module is installed', () => {
    expect(downloadPlatformFor(soundcloud, new Set(['soundcloud']))).toBe('soundcloud');
  });

  it('hands an OrpheusDL site to yt-dlp when its module is missing', () => {
    expect(detectPlatform(soundcloud)).toBe('soundcloud');
    expect(downloadPlatformFor(soundcloud, new Set(['qobuz']))).toBe('generic');
  });

  it('leaves the built-in services alone', () => {
    expect(downloadPlatformFor('https://open.spotify.com/album/x', new Set())).toBe('spotify');
    expect(downloadPlatformFor('https://www.qobuz.com/album/x', new Set())).toBe('qobuz');
  });

  it('keeps empty input undetected', () => {
    expect(downloadPlatformFor('', new Set())).toBeNull();
  });
});
