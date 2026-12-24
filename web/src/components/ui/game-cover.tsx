import { cva, type VariantProps } from "class-variance-authority";
import { useState } from "react";
import { api } from "@/lib/api";
import { cn, initials, tileColor } from "@/lib/utils";

/** Portrait (2:3) like Steam's library capsules; the fallback tile keeps the same shape. */
const coverVariants = cva(
  "relative flex shrink-0 items-center justify-center overflow-hidden rounded-md font-semibold text-tile-foreground ring-1 ring-border ring-inset",
  {
    variants: {
      size: {
        xs: "h-9 w-6 text-[9px]",
        sm: "h-12 w-8 text-[11px]",
        md: "h-[60px] w-10 text-[13px]",
        lg: "h-[120px] w-20 text-2xl",
      },
    },
    defaultVariants: { size: "sm" },
  },
);

/** `cover`: the tag of the picture the server has, or `null` for none. */
type CoverGame = { id: string; cover: string | null };

/** A game's cover from this server, or the coloured tile with initials when there is none or it
 * does not load. `priority`: seen at once, so it is loaded at once. Decorative: the game's name always stands next to it. */
export function GameCover({
  game,
  title,
  size,
  className,
  priority = false,
}: { game: CoverGame; title: string; className?: string; priority?: boolean } & VariantProps<
  typeof coverVariants
>) {
  // Remembered per picture: a new cover is tried even if the last one did not load.
  const [failed, setFailed] = useState<string | null>(null);
  const showImage = game.cover !== null && failed !== game.cover;
  return (
    <span
      aria-hidden="true"
      data-cover={showImage ? "image" : "initials"}
      className={cn(coverVariants({ size }), className)}
      style={showImage ? undefined : { background: tileColor(title) }}
    >
      {showImage ? (
        <img
          src={api.coverUrl(game.id, game.cover ?? "")}
          alt=""
          loading={priority ? "eager" : "lazy"}
          decoding="async"
          className="size-full object-cover"
          onError={() => setFailed(game.cover)}
        />
      ) : (
        initials(title)
      )}
    </span>
  );
}
