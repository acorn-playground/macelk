// MacElk's own ROMs, as the Mac app bundles them (Sources/ElkROMs: Acorn's
// and the expansions' makers' copyright, not GPL), built into the page as
// assets so it starts with a working Electron.

import type { ROMName } from "./messages.ts";

const urls = import.meta.glob([
  "../../Sources/ElkROMs/ROMs/os100.rom",
  "../../Sources/ElkROMs/ROMs/basic2.rom",
  "../../Sources/ElkROMs/ROMs/plus1-100.rom",
  "../../Sources/ElkROMs/ROMs/adfs100.rom",
  "../../Sources/ElkROMs/ROMs/acp-dfs220.rom",
], { query: "?url", import: "default", eager: true }) as Record<string, string>;

const files: Record<ROMName, string> = {
  os: "os100.rom", basic: "basic2.rom", plus1: "plus1-100.rom", adfs: "adfs100.rom", dfs: "acp-dfs220.rom",
};

/** A bundled ROM, or null if it isn't there. */
export async function bundledROM(name: ROMName): Promise<ArrayBuffer | null> {
  const url = Object.entries(urls).find(([file]) => file.endsWith(`/${files[name]}`))?.[1];
  if (!url) return null;
  try {
    const response = await fetch(url);
    return response.ok ? await response.arrayBuffer() : null;
  } catch {
    return null;
  }
}
