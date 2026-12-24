import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { ErrorNote } from "@/components/ui/error-note";
import { Input, Label } from "@/components/ui/input";
import { api } from "@/lib/api";
import { m } from "@/paraglide/messages";

/** Changes the password; the current one is asked for, as an open browser may not be the person's. */
export function PasswordCard() {
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const change = useMutation({
    mutationFn: () => api.changePassword(current, next),
    onSuccess: () => {
      setCurrent("");
      setNext("");
    },
  });
  return (
    <Card>
      <CardHeader>
        <div className="flex flex-col gap-0.5">
          <CardTitle>{m.password_title()}</CardTitle>
          <CardDescription>{m.password_change_text()}</CardDescription>
        </div>
      </CardHeader>
      <CardContent>
        <form
          className="flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            change.mutate();
          }}
        >
          {/* For password managers, which otherwise ask whose password it is. */}
          <input type="text" name="username" autoComplete="username" value="admin" readOnly hidden />
          <div className="flex min-w-48 flex-1 flex-col gap-1.5">
            <Label htmlFor="password-current">{m.password_current()}</Label>
            <Input
              id="password-current"
              type="password"
              autoComplete="current-password"
              value={current}
              onChange={(e) => setCurrent(e.target.value)}
              required
            />
          </div>
          <div className="flex min-w-48 flex-1 flex-col gap-1.5">
            <Label htmlFor="password-new">{m.password_new()}</Label>
            <Input
              id="password-new"
              type="password"
              autoComplete="new-password"
              minLength={8}
              value={next}
              onChange={(e) => setNext(e.target.value)}
              required
            />
          </div>
          <Button type="submit" variant="outline" disabled={change.isPending}>
            {m.password_change()}
          </Button>
          <ErrorNote error={change.error} className="w-full" />
          {change.isSuccess && (
            <p role="status" className="w-full text-sm text-success">
              {m.password_changed()}
            </p>
          )}
        </form>
      </CardContent>
    </Card>
  );
}
