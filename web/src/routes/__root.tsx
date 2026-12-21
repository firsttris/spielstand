import { type QueryClient, useQuery } from "@tanstack/react-query";
import { createRootRouteWithContext, Navigate, Outlet, useLocation } from "@tanstack/react-router";
import { AppShell } from "@/components/app-shell";
import { api } from "@/lib/api";

export const Route = createRootRouteWithContext<{ queryClient: QueryClient }>()({
  component: Root,
});

function Root() {
  const location = useLocation();
  const session = useQuery({ queryKey: ["session"], queryFn: api.session });
  const onLogin = location.pathname === "/login";

  if (session.isPending) return null;
  const loggedIn = session.data?.loggedIn ?? false;
  if (!loggedIn && !onLogin) return <Navigate to="/login" />;
  if (loggedIn && onLogin) return <Navigate to="/" />;
  if (onLogin) return <Outlet />;

  return (
    <AppShell>
      <Outlet />
    </AppShell>
  );
}
