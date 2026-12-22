import { afterEach, describe, expect, it } from "vitest";
import { getLocale, overwriteGetLocale } from "@/paraglide/runtime";
import { ApiError } from "./api";
import { errorText, hasCode } from "./errors";

const original = getLocale;
const speak = (locale: "de" | "en") => overwriteGetLocale(() => locale);
afterEach(() => overwriteGetLocale(original));

describe("errorText", () => {
  it("says a refusal in the person's language, whatever language the server's text has", () => {
    const offline = new ApiError(409, "Das Gerät ist nicht verbunden", "deviceOffline");
    const tooMany = new ApiError(429, "too many failed attempts; wait a minute", "tooManyAttempts");
    speak("en");
    expect(errorText(offline)).toBe("The device is not connected.");
    speak("de");
    expect(errorText(offline)).toBe("Das Gerät ist nicht verbunden.");
    expect(errorText(tooMany)).toBe("Zu viele Fehlversuche. Warte eine Minute.");
  });

  it("names what the refusal is about", () => {
    speak("en");
    const text = errorText(new ApiError(400, "<home>/*: …", "customTooBroad", "<home>/*"));
    expect(text).toMatch(/^<home>\/\*: the first folder/);
  });

  it("keeps the server's text for a refusal it has no words for", () => {
    speak("en");
    const known = new ApiError(400, "no prefix", "badRequest");
    const newer = new ApiError(409, "the disk is full", "diskFull" as never);
    expect(errorText(known)).toBe("The server refuses this: no prefix");
    expect(errorText(newer)).toBe("The server refuses this: the disk is full");
  });

  it("does not show a proxy's page or the browser's words", () => {
    speak("en");
    expect(errorText(new ApiError(502, "<html>Bad Gateway</html>"))).not.toContain("html");
    expect(errorText(new TypeError("Failed to fetch"))).toBe("The server cannot be reached.");
  });
});

it("a code tells the server's own answer from a proxy's", () => {
  expect(hasCode(new ApiError(404, "not found", "notFound"), "notFound")).toBe(true);
  expect(hasCode(new ApiError(404, "404 page not found"), "notFound")).toBe(false);
  expect(hasCode(new ApiError(404, "404 page not found"))).toBe(false);
});
