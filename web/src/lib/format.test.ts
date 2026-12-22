import { afterEach, describe, expect, it } from "vitest";
import { getLocale, overwriteGetLocale } from "@/paraglide/runtime";
import { dateTime, dayName, duration, relative } from "./format";

const original = getLocale;
afterEach(() => overwriteGetLocale(original));

const now = new Date(2026, 11, 22, 12, 0);
const at = (year: number, month = 12, day = 22) => new Date(year, month - 1, day, 10, 0).toISOString();

describe("dates", () => {
  it("name the year when it is not the current one", () => {
    overwriteGetLocale(() => "en");
    expect(dateTime(at(2023), now)).toMatch(/Dec 22, 2023/);
    expect(dateTime(at(2026), now)).toMatch(/Dec 22/);
    expect(dateTime(at(2026), now)).not.toContain("2026");
    expect(dayName(at(2025, 12, 31), now)).toContain("2025");
    expect(dayName(at(2026, 1, 1), now)).not.toContain("2026");
    overwriteGetLocale(() => "de");
    expect(dateTime(at(2023), now)).toMatch(/22\. Dez\. 2023/);
  });
});

describe("duration", () => {
  it.each([
    [0, "0 min"],
    [55 * 60, "55 min"],
    [3569, "59 min"],
    [3570, "1 h 00 min"],
    [3599, "1 h 00 min"],
    [3900, "1 h 05 min"],
    [7170, "2 h 00 min"],
  ])("of %i seconds is %s", (seconds, text) => expect(duration(seconds)).toBe(text));
});

describe("relative", () => {
  const ago = (seconds: number) => relative(new Date(now.getTime() - seconds * 1000).toISOString(), now);
  it("never says 60 minutes or 24 hours", () => {
    overwriteGetLocale(() => "en");
    expect(ago(30)).toBe("this minute");
    expect(ago(3599)).toBe("59 minutes ago");
    expect(ago(3600)).toBe("1 hour ago");
    expect(ago(24 * 3600 - 1)).toBe("23 hours ago");
  });

  // "yesterday" and "last year" name a time of the calendar, not a number of hours.
  it.each([
    ["the day before yesterday", new Date(2026, 11, 20, 1, 0), new Date(2026, 11, 22, 0, 30), /yesterday/],
    ["two calendar years ago", new Date(2025, 0, 4), new Date(2027, 0, 2), /last year/],
  ])("does not call %s by the name of a nearer time", (_, then, later, wrong) => {
    overwriteGetLocale(() => "en");
    expect(relative(then.toISOString(), later)).not.toMatch(wrong);
  });
});
