import { describe, expect, it } from "vitest";
import { m } from "@/paraglide/messages";

describe("plural messages", () => {
  it("say one and many in German and English", () => {
    expect(m.versions_count({ n: 1 }, { locale: "de" })).toBe("1 Version");
    expect(m.versions_count({ n: 4 }, { locale: "de" })).toBe("4 Versionen");
    expect(m.versions_count({ n: 1 }, { locale: "en" })).toBe("1 version");
    expect(m.files_count({ n: 2 }, { locale: "en" })).toBe("2 files");
    expect(m.status_devices({ online: 2, total: 3 }, { locale: "de" })).toBe("2 von 3 Geräten online");
    expect(m.status_devices({ online: 1, total: 1 }, { locale: "en" })).toBe("1 of 1 device online");
    expect(m.import_done({ games: 1, versions: 3, skipped: 0 }, { locale: "de" })).toBe(
      "1 Spiel mit 3 Versionen übernommen, 0 übersprungen.",
    );
  });
});
