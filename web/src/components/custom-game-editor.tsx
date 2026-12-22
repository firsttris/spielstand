import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import type { CustomGame } from "@/bindings/CustomGame";
import { Button } from "@/components/ui/button";
import { ErrorNote } from "@/components/ui/error-note";
import { Input, Label, Textarea } from "@/components/ui/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { api } from "@/lib/api";
import { emptyForm, toCustomGame, toForm } from "@/lib/custom-games";
import { parseLines } from "@/lib/lines";
import { m } from "@/paraglide/messages";

/** Adds a custom game for every device, or changes `editing` (a proposal is taken over with it).
 * Mounted anew for every game it edits, and when it is done. */
export function CustomGameEditor({ editing, onDone }: { editing?: CustomGame; onDone: () => void }) {
  const client = useQueryClient();
  const [form, setForm] = useState(editing ? toForm(editing) : emptyForm);
  const paths = useRef<HTMLTextAreaElement>(null);
  // The form is below the list, maybe out of view: a click on Edit leads there.
  useEffect(() => {
    if (editing) paths.current?.focus();
  }, [editing]);
  const save = useMutation({
    mutationFn: () => api.putCustomGame(toCustomGame(form)),
    onSuccess: () => {
      onDone();
      return client.invalidateQueries({ queryKey: ["customGames"] });
    },
  });
  return (
    <form
      className="flex flex-col gap-3"
      aria-labelledby="custom-editor-title"
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate();
      }}
    >
      <h3 id="custom-editor-title" className="text-sm font-semibold">
        {editing ? m.custom_editing({ game: editing.name }) : m.custom_adding()}
      </h3>
      <div className="flex flex-wrap gap-3">
        <div className="flex min-w-60 flex-[2_1_240px] flex-col gap-1.5">
          <Label htmlFor="custom-name">{m.custom_name()}</Label>
          <Input
            id="custom-name"
            value={form.name}
            onChange={(e) => setForm({ ...form, name: e.target.value })}
            // The versions hang on the name: another one would be another game next to this one.
            readOnly={!!editing}
            aria-describedby={editing ? "custom-name-fixed" : undefined}
            className="read-only:bg-muted read-only:text-muted-foreground"
            required
          />
          {editing && (
            <p id="custom-name-fixed" className="text-xs text-muted-foreground">
              {m.custom_name_fixed()}
            </p>
          )}
        </div>
        <div className="flex min-w-48 flex-[1_1_200px] flex-col gap-1.5">
          <Label htmlFor="custom-kind">{m.custom_kind()}</Label>
          <Select
            value={form.extend ? "extend" : "new"}
            onValueChange={(v) => setForm({ ...form, extend: v === "extend" })}
          >
            <SelectTrigger id="custom-kind">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="new">{m.custom_kind_new()}</SelectItem>
              <SelectItem value="extend">{m.custom_kind_extend()}</SelectItem>
            </SelectContent>
          </Select>
        </div>
      </div>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="custom-paths">{m.custom_paths()}</Label>
        <Textarea
          id="custom-paths"
          ref={paths}
          className="font-mono text-[13px]"
          rows={Math.max(2, parseLines(form.paths).length + 1)}
          value={form.paths}
          onChange={(e) => setForm({ ...form, paths: e.target.value })}
          // i18n-ignore: an example path
          placeholder="<xdgData>/Game/saves"
          required
        />
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Button type="submit" variant="outline" disabled={save.isPending}>
          {m.custom_save()}
        </Button>
        {editing && (
          <Button type="button" variant="ghost" onClick={onDone}>
            {m.custom_cancel()}
          </Button>
        )}
        <ErrorNote error={save.error} />
      </div>
    </form>
  );
}
