import { cva, type VariantProps } from "class-variance-authority";
import { useState } from "react";
import { api } from "@/lib/api";
import { cn, initials, tileColor } from "@/lib/utils";

/** Portrait (2:3) like Steam's library capsules; the fallback tile keeps the same shape. */
const coverVariants = cva(
  "relative flex shrink-0 items-center justify-center overflow-hidden rounded-md font-semibold text-[#111214] ring-1 ring-border ring-inset",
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

type CoverGame = { id: string; cover: boolean };

/** A game's cover from this server, or the coloured tile with initials when there is none or it
 * does not load. Decorative: the game's name always stands next to it. */
export function GameCover({
  game,
  title,
  size,
  className,
}: { game: CoverGame; title: string; className?: string } & VariantProps<typeof coverVariants>) {
  const [failed, setFailed] = useState(false);
  const showImage = game.cover && !failed;
  return (
    <span
      aria-hidden="true"
      data-cover={showImage ? "image" : "initials"}
      className={cn(coverVariants({ size }), className)}
      style={showImage ? undefined : { background: tileColor(title) }}
    >
      {showImage ? (
        <img
          src={api.coverUrl(game.id)}
          alt=""
          loading="lazy"
          decoding="async"
          className="size-full object-cover"
          onError={() => setFailed(true)}
        />
      ) : (
        initials(title)
      )}
    </span>
  );
}
