import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { PathText } from "./path-text";

afterEach(cleanup);

describe("PathText", () => {
  it("shortens a long path in the middle and keeps the whole for tooltip and screen readers", () => {
    const path = "/home/tristan/Games/Hades II/prefix/drive_c/users/steamuser/AppData/Roaming/Hades";
    render(<PathText path={path} max={48} />);
    const code = screen.getByTitle(path);
    expect(code.querySelector("[aria-hidden=true]")?.textContent).toBe(
      "/home/tristan/…/AppData/Roaming/Hades",
    );
    expect(code.querySelector(".sr-only")?.textContent).toBe(path);
    expect(screen.getByRole("button", { name: /Pfad kopieren|Copy path/ })).toBeTruthy();
  });

  it("shows a short path as it is", () => {
    render(<PathText path="~/Games" />);
    expect(screen.getByTitle("~/Games").querySelector("[aria-hidden=true]")?.textContent).toBe("~/Games");
  });
});
