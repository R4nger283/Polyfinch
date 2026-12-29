/** The computer in words that help to understand a problem, and that say nothing about its owner. */
export interface SystemInfo {
  /** `Windows 11 (15.0.0), x86 64-bit`. */
  system: string;
  /** `Microsoft Edge WebView2 159.0.3500.20`. */
  webView: string;
  processors: number | null;
  /** In GB; browsers round it and stop counting early. */
  memory: number | null;
  /** `1920×1080, 125 %`. */
  screen: string;
}

/** Chromium tells more than the TypeScript types know. */
interface ChromiumNavigator {
  deviceMemory?: number;
  userAgentData?: {
    getHighEntropyValues(hints: string[]): Promise<{
      platform?: string;
      platformVersion?: string;
      architecture?: string;
      bitness?: string;
      fullVersionList?: { brand: string; version: string }[];
    }>;
  };
}

/** For the few sentences that name something of Windows. */
export const isWindows = (): boolean => navigator.userAgent.includes('Windows');

/** What draws the window in Linux and macOS. Chromium says that it is WebKit too. */
export const isWebKit = ({ userAgent }: Pick<Navigator, 'userAgent'> = navigator): boolean =>
  userAgent.includes('AppleWebKit') && !userAgent.includes('Chrome');

/** Never fails: what cannot be found out is left empty. */
export async function describeSystem(
  source: Navigator & ChromiumNavigator = navigator,
): Promise<SystemInfo> {
  const hints = ['platformVersion', 'architecture', 'bitness', 'fullVersionList'];
  const about = await source.userAgentData?.getHighEntropyValues(hints).catch(() => undefined);
  const { platform = '', platformVersion = '', architecture = '', bitness = '' } = about ?? {};
  const name = systemName(platform, platformVersion);
  // The other names are Chromium's own and a made-up one that changes.
  const programs = about?.fullVersionList?.filter(({ brand }) => !/not.*brand/i.test(brand)) ?? [];
  const program = programs.find(({ brand }) => brand !== 'Chromium') ?? programs[0];
  return {
    system: name
      ? `${name} (${platformVersion}), ${architecture} ${bitness}-bit`
      : source.userAgent,
    webView: program ? `${program.brand} ${program.version}` : '',
    processors: source.hardwareConcurrency || null,
    memory: source.deviceMemory ?? null,
    screen: describeScreen(),
  };
}

/** Windows 11 still calls itself 10 almost everywhere; Chromium counts on from 13. */
function systemName(platform: string, version: string): string {
  if (platform !== 'Windows') return platform;
  const major = Number.parseInt(version);
  return major >= 13 ? 'Windows 11' : major >= 1 ? 'Windows 10' : 'Windows';
}

function describeScreen(): string {
  if (typeof window === 'undefined') return '';
  const { screen, devicePixelRatio } = window;
  const [width, height] = [screen.width, screen.height].map((side) =>
    Math.round(side * devicePixelRatio),
  );
  return `${String(width)}×${String(height)}, ${String(Math.round(devicePixelRatio * 100))} %`;
}
