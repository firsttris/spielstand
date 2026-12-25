import { afterEach, beforeAll, expect, mock, test } from "bun:test";
import { GlobalRegistrator } from "@happy-dom/global-registrator";
import type { ReactElement, ReactNode } from "react";
import type { StatusAnswer } from "./agent";

// Stand-ins for Steam's components and for Decky's bridge to `main.py`.
const calls: unknown[][] = [];
const toasts: string[] = [];
const modals: ReactElement<{ onOK: () => void; strDescription: string }>[] = [];
const answers: { status: StatusAnswer; answer: unknown; sync: unknown } = {
  status: {
    ok: true,
    problem: null,
    text: "",
    status: {
      device: "deck",
      server: "",
      online: true,
      games: 1,
      pending: 0,
      conflicts: [
        {
          game: "Hades",
          title: null,
          mineAt: null,
          theirs: { id: "v2", device: "1", deviceName: "Office", createdAt: "2026-12-24T19:00:00Z" },
        },
      ],
    },
  },
  answer: { ok: true, problem: null, text: "" },
  sync: { ok: false, problem: "failed", text: "One game could not be synced." },
};

type Shown = { children?: ReactNode; label?: ReactNode; description?: ReactNode; title?: string };
const Shown = ({ title, label, description, children }: Shown) => (
  <div>
    {title}
    {label}
    {description}
    {children}
  </div>
);

const ButtonItem = ({ onClick, disabled, ...shown }: Shown & { onClick: () => void; disabled: boolean }) => (
  <button type="button" onClick={onClick} disabled={disabled}>
    <Shown {...shown} />
  </button>
);

mock.module("@decky/ui", () => ({
  ButtonItem,
  ConfirmModal: () => null,
  Field: Shown,
  PanelSection: Shown,
  PanelSectionRow: Shown,
  showModal: (modal: (typeof modals)[number]) => modals.push(modal),
  staticClasses: { Title: "title" },
}));
mock.module("@decky/api", () => ({
  callable:
    (name: keyof typeof answers) =>
    async (...args: unknown[]) => {
      calls.push([name, ...args]);
      return answers[name];
    },
  definePlugin: (make: () => { content: ReactNode }) => make,
  toaster: { toast: ({ body }: { body: string }) => toasts.push(body) },
  useQuickAccessVisible: () => true,
}));

beforeAll(() => {
  GlobalRegistrator.register();
  Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
});
afterEach(() => {
  document.body.innerHTML = "";
});

async function open() {
  const [{ act }, { createRoot }, plugin] = await Promise.all([
    import("react"),
    import("react-dom/client"),
    import("./index"),
  ]);
  const make = plugin.default as unknown as () => { content: ReactNode };
  const root = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(root).render(make().content));
  const press = (text: string) =>
    act(async () => {
      const button = [...document.querySelectorAll("button")].find((b) => b.textContent?.includes(text));
      if (!button) throw new Error(`no button "${text}" in: ${document.body.textContent}`);
      button.click();
    });
  return { act, press };
}

test("a conflict is answered only after a question", async () => {
  const { act, press } = await open();
  expect(document.body.textContent).toContain("Hades");
  await press("Load the state of Office");
  expect(calls).toEqual([["status", "en"]]);
  const question = modals.at(-1);
  expect(question?.props.strDescription).toContain("stays a version");
  await act(async () => question?.props.onOK());
  expect(calls.slice(1)).toEqual([
    ["answer", "en", "Hades", "theirs", "v2"],
    ["status", "en"],
  ]);
  expect(toasts).toEqual(["Done"]);
});

test("an answer about a state that is no longer the current one shows the new one", async () => {
  const { act, press } = await open();
  const { status } = answers.status;
  if (!status) throw new Error("no status");
  await press("Load the state of Office");
  const changed = "Hades: another state is the current one by now";
  answers.answer = { ok: false, problem: "failed", text: changed };
  const [conflict] = status.conflicts;
  if (!conflict) throw new Error("no conflict");
  const theirs = { ...conflict.theirs, id: "v3", deviceName: "Laptop" };
  answers.status = { ...answers.status, status: { ...status, conflicts: [{ ...conflict, theirs }] } };
  await act(async () => modals.at(-1)?.props.onOK());
  expect(calls.at(-2)).toEqual(["answer", "en", "Hades", "theirs", "v2"]);
  expect(toasts.at(-1)).toBe(changed);
  expect(document.body.textContent).toContain("Load the state of Laptop");
});

test("a sync that fails says why", async () => {
  const { press } = await open();
  await press("Sync now");
  expect(toasts.at(-1)).toBe("One game could not be synced.");
});

test("without an agent the page says what to do", async () => {
  answers.status = { ok: false, problem: "missing", text: "" };
  await open();
  expect(document.body.textContent).toContain("Pair it in desktop mode");
});
