import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { useState } from "react";
import { Brand } from "@/components/app-shell";
import { Switches } from "@/components/app-switches";
import { Button } from "@/components/ui/button";
import { Input, Label } from "@/components/ui/input";
import { api } from "@/lib/api";
import { errorText, isUnauthorized } from "@/lib/errors";
import { m } from "@/paraglide/messages";

export const Route = createFileRoute("/login")({ component: Login });

function Login() {
  const client = useQueryClient();
  const session = useQuery({ queryKey: ["session"], queryFn: api.session });
  const setup = session.data?.setupRequired ?? false;
  const [password, setPassword] = useState("");
  const submit = useMutation({
    mutationFn: () => (setup ? api.setup(password) : api.login(password)),
    onSuccess: (info) => client.setQueryData(["session"], info),
  });
  const error = submit.error && (isUnauthorized(submit.error) ? m.login_wrong() : errorText(submit.error));

  // As in haul and namarr: the name, then language and theme, then the form
  return (
    <main className="flex min-h-dvh items-center justify-center bg-background p-4">
      <form
        className="flex w-full max-w-[380px] flex-col gap-4 rounded-[14px] border border-border bg-card p-6"
        onSubmit={(e) => {
          e.preventDefault();
          submit.mutate();
        }}
      >
        <Brand size="lg" />
        <Switches />
        <div className="flex flex-col gap-1">
          {/* The login's title is the app's name, which the brand above already shows */}
          <h1 className={setup ? "text-base font-semibold" : "sr-only"}>
            {setup ? m.setup_title() : m.login_title()}
          </h1>
          <p className="text-[13px] text-muted-foreground">{setup ? m.setup_text() : m.login_text()}</p>
        </div>
        <div className="flex flex-col gap-2">
          <Label htmlFor="password">{m.login_password()}</Label>
          <Input
            id="password"
            type="password"
            autoComplete={setup ? "new-password" : "current-password"}
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            minLength={setup ? 8 : undefined}
            required
            autoFocus
          />
        </div>
        {error && (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        )}
        <Button type="submit" className="h-11" disabled={submit.isPending}>
          {setup ? m.setup_submit() : m.login_submit()}
        </Button>
      </form>
    </main>
  );
}
