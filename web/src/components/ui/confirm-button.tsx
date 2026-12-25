import type { VariantProps } from "class-variance-authority";
import { useId, useState } from "react";
import { Button, type buttonVariants } from "@/components/ui/button";
import { m } from "@/paraglide/messages";

/** Stable, so React calls it only when the button appears. */
const focus = (button: HTMLButtonElement | null) => button?.focus();

type Asked = "never" | "now" | "declined";

/** A button whose click asks first, in its place: `question`, with `confirm` or cancel to answer.
 * The keyboard starts at cancel, and is back at the button after it. */
export function ConfirmButton({
  question,
  confirm,
  onConfirm,
  disabled,
  children,
  ...look
}: {
  question: string;
  confirm: string;
  onConfirm: () => void;
  disabled?: boolean;
  className?: string;
  "aria-describedby"?: string;
  children: React.ReactNode;
} & VariantProps<typeof buttonVariants>) {
  const questionId = useId();
  const [asked, setAsked] = useState<Asked>("never");
  if (asked !== "now")
    return (
      <Button
        {...look}
        size="sm"
        disabled={disabled}
        ref={asked === "declined" ? focus : undefined}
        onClick={() => setAsked("now")}
      >
        {children}
      </Button>
    );
  return (
    <fieldset
      aria-labelledby={questionId}
      className="flex w-full flex-col gap-2 rounded-lg border border-destructive/50 p-3"
    >
      <p id={questionId} role="alert" className="text-sm">
        {question}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          variant="destructive"
          disabled={disabled}
          onClick={() => {
            setAsked("never");
            onConfirm();
          }}
        >
          {confirm}
        </Button>
        <Button size="sm" variant="outline" ref={focus} onClick={() => setAsked("declined")}>
          {m.cancel()}
        </Button>
      </div>
    </fieldset>
  );
}
