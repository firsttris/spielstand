import { type QueryClient, useQuery } from "@tanstack/react-query";
import { createRootRouteWithContext, Navigate, Outlet, useLocation } from "@tanstack/react-router";
import { AppShell } from "@/components/app-shell";
import { api } from "@/lib/api";
import { m } from "@/paraglide/messages";

export const Route = createRootRouteWithContext<{ queryClient: QueryClient }>()({
  component: Root,
});

function Root() {
  const location = useLocation();
  const session = useQuery({ queryKey: ["session"], queryFn: api.session });
  const onLogin = location.pathname === "/login";

  // Without an answer nobody knows whether there is a session; asked again until there is one.
  if (!session.data)
    return session.errorUpdateCount > 0 ? (
      <main className="flex min-h-dvh items-center justify-center p-4">
        <p role="alert">{m.session_trouble()}</p>
      </main>
    ) : null;
  const { loggedIn } = session.data;
  if (!loggedIn && !onLogin) return <Navigate to="/login" />;
  if (loggedIn && onLogin) return <Navigate to="/" />;
  if (onLogin) return <Outlet />;

  return (
    <AppShell>
      <Outlet />
    </AppShell>
  );
}
