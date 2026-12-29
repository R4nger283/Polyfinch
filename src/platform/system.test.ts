import { expect, it } from 'vitest';
import { describeSystem, isWebKit } from './system';

const browser = (more: object) =>
  ({ userAgent: 'Mozilla/5.0 (X11)', hardwareConcurrency: 8, ...more }) as unknown as Navigator;
const withHints = (hints: object) =>
  browser({ userAgentData: { getHighEntropyValues: () => Promise.resolve(hints) } });

it('names Windows as people know it, and the web view', async () => {
  const hints = { platform: 'Windows', architecture: 'x86', bitness: '64' };
  const fullVersionList = [
    { brand: 'Chromium', version: '159.0.1' },
    { brand: 'Microsoft Edge WebView2', version: '159.0.2' },
    { brand: 'Not;A=Brand', version: '99.0' },
  ];
  const eleven = withHints({ ...hints, platformVersion: '15.0.0', fullVersionList });
  expect(await describeSystem(eleven)).toMatchObject({
    system: 'Windows 11 (15.0.0), x86 64-bit',
    webView: 'Microsoft Edge WebView2 159.0.2',
    processors: 8,
    memory: null,
  });
  const ten = withHints({ ...hints, platformVersion: '10.0.0' });
  expect((await describeSystem(ten)).system).toBe('Windows 10 (10.0.0), x86 64-bit');
});

it('falls back to what every browser says', async () => {
  const refusing = { getHighEntropyValues: () => Promise.reject(new Error('blocked')) };
  for (const source of [browser({}), browser({ userAgentData: refusing })]) {
    expect(await describeSystem(source)).toMatchObject({
      system: 'Mozilla/5.0 (X11)',
      webView: '',
    });
  }
});

it('tells WebKit from Chromium, which has its name too', () => {
  const webKit = 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko)';
  expect(isWebKit({ userAgent: webKit })).toBe(true);
  expect(isWebKit({ userAgent: `${webKit} Version/26.0 Safari/605.1.15` })).toBe(true);
  expect(isWebKit({ userAgent: `${webKit} Chrome/143.0.0.0 Safari/537.36 Edg/143.0` })).toBe(false);
});
