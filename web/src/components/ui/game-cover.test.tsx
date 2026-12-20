import { cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { GameCover } from "./game-cover";

afterEach(cleanup);

const cover = (container: HTMLElement) => container.querySelector("[data-cover]");

describe("GameCover", () => {
  it("shows the server's picture when the game has a cover", () => {
    const { container } = render(
      <GameCover game={{ id: "Hades II", cover: "1145350.jpg" }} title="Hades II" />,
    );
    expect(cover(container)?.getAttribute("data-cover")).toBe("image");
    expect(container.querySelector("img")?.getAttribute("src")).toBe(
      "/api/games/Hades%20II/cover?v=1145350.jpg",
    );
  });

  it("keeps the tile with initials without a cover", () => {
    const { container } = render(<GameCover game={{ id: "Pixel Quest", cover: null }} title="Pixel Quest" />);
    expect(cover(container)?.textContent).toBe("PQ");
    expect(container.querySelector("img")).toBeNull();
  });

  it("falls back to the initials when the picture does not load", () => {
    const { container } = render(
      <GameCover game={{ id: "Hollow Knight", cover: "367520.jpg" }} title="Hollow Knight" />,
    );
    const img = container.querySelector("img");
    if (!img) throw new Error("no image");
    fireEvent.error(img);
    expect(cover(container)?.textContent).toBe("HK");
  });

  it("tries a new picture even after the last one failed", () => {
    const game = (tag: string) => <GameCover game={{ id: "Pixel Quest", cover: tag }} title="Pixel Quest" />;
    const { container, rerender } = render(game("game-1.png"));
    const img = container.querySelector("img");
    if (!img) throw new Error("no image");
    fireEvent.error(img);
    expect(cover(container)?.getAttribute("data-cover")).toBe("initials");
    rerender(game("game-2.png"));
    expect(container.querySelector("img")?.getAttribute("src")).toBe(
      "/api/games/Pixel%20Quest/cover?v=game-2.png",
    );
  });
});
