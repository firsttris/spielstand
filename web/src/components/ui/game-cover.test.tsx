import { cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { GameCover } from "./game-cover";

afterEach(cleanup);

const cover = (container: HTMLElement) => container.querySelector("[data-cover]");

describe("GameCover", () => {
  it("shows the server's picture when the game has a cover", () => {
    const { container } = render(<GameCover game={{ id: "Hades II", cover: true }} title="Hades II" />);
    expect(cover(container)?.getAttribute("data-cover")).toBe("image");
    expect(container.querySelector("img")?.getAttribute("src")).toBe("/api/games/Hades%20II/cover");
  });

  it("keeps the tile with initials without a cover", () => {
    const { container } = render(
      <GameCover game={{ id: "Pixel Quest", cover: false }} title="Pixel Quest" />,
    );
    expect(cover(container)?.textContent).toBe("PQ");
    expect(container.querySelector("img")).toBeNull();
  });

  it("falls back to the initials when the picture does not load", () => {
    const { container } = render(
      <GameCover game={{ id: "Hollow Knight", cover: true }} title="Hollow Knight" />,
    );
    const img = container.querySelector("img");
    if (!img) throw new Error("no image");
    fireEvent.error(img);
    expect(cover(container)?.textContent).toBe("HK");
  });
});
