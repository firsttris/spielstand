import { MutationCache, QueryCache, QueryClient } from "@tanstack/react-query";
import { hasCode, isUnauthorized } from "./errors";

const POLL_AFTER_ERROR = 5_000;

/** The server's answers for every page. A request that says the session is over asks for the
 * session again, which leads to the login. */
export function createQueryClient(): QueryClient {
  const onError = (error: unknown) => {
    if (isUnauthorized(error)) void client.invalidateQueries({ queryKey: ["session"] });
  };
  const client = new QueryClient({
    queryCache: new QueryCache({ onError }),
    mutationCache: new MutationCache({ onError }),
    defaultOptions: {
      queries: {
        staleTime: 2_000,
        refetchOnWindowFocus: true,
        // An answer of the server is final; only a request that did not get through is sent again.
        retry: (failures, error) => failures < 1 && !hasCode(error),
        // What is loaded once still arrives when the server is back.
        refetchInterval: ({ state, meta }) =>
          state.status === "error" && !meta?.ownError ? POLL_AFTER_ERROR : false,
        // The server is in the home network: what the browser thinks of the internet says nothing
        // about it, and a request held back would neither arrive nor fail.
        networkMode: "always",
      },
      mutations: { networkMode: "always" },
    },
  });
  return client;
}
