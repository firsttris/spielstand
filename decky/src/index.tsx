import { callable, definePlugin, toaster, useQuickAccessVisible } from "@decky/api";
import {
  ButtonItem,
  ConfirmModal,
  Field,
  PanelSection,
  PanelSectionRow,
  showModal,
  staticClasses,
} from "@decky/ui";
import { useCallback, useEffect, useState } from "react";
import type { Answer, Conflict, Keep, StatusAnswer } from "./agent";
import { choice, type Lang, langOf, means, nameOf, stateLines, texts, trouble } from "./text";

const fetchStatus = callable<[lang: Lang], StatusAnswer>("status");
const syncAll = callable<[lang: Lang], Answer>("sync");
const answerConflict = callable<[lang: Lang, game: string, keep: Keep, seen: string], Answer>("answer");

/** Steam's language, as Decky itself takes it (decky-loader, frontend/src/start.tsx). */
const lang = langOf(navigator.language);
const t = texts[lang];

/** The gamepad of the web UI's logo, drawn here to need no icon package. */
const Gamepad = () => (
  <svg viewBox="0 0 24 24" width="1em" height="1em" fill="none" stroke="currentColor" strokeWidth="2">
    <title>Spielstand</title>
    <path d="M6 11h4M8 9v4M15 12h.01M18 10h.01" strokeLinecap="round" />
    <path d="M17.3 5H6.7a4 4 0 0 0-4 3.6C2.6 9.4 2 14.5 2 16a3 3 0 0 0 3 3c1 0 1.5-.5 2-1l1.4-1.4a2 2 0 0 1 1.4-.6h4.4a2 2 0 0 1 1.4.6L17 18c.5.5 1 1 2 1a3 3 0 0 0 3-3c0-1.5-.6-6.6-.7-7.4a4 4 0 0 0-4-3.6Z" />
  </svg>
);

function ConflictRows({
  conflict,
  busy,
  onAnswer,
}: {
  conflict: Conflict;
  busy: boolean;
  onAnswer: (keep: Keep) => void;
}) {
  const ask = (keep: Keep) =>
    showModal(
      <ConfirmModal
        strTitle={t.sure(nameOf(conflict))}
        strDescription={means(lang, conflict, keep)}
        strOKButtonText={choice(lang, conflict, keep).label}
        strCancelButtonText={t.cancel}
        onOK={() => onAnswer(keep)}
      />,
    );
  return (["mine", "theirs"] as const).map((keep, i) => {
    const { label, saved } = choice(lang, conflict, keep);
    return (
      <PanelSectionRow key={keep}>
        <ButtonItem
          layout="below"
          label={i === 0 ? nameOf(conflict) : undefined}
          description={saved}
          disabled={busy}
          onClick={() => ask(keep)}
        >
          {label}
        </ButtonItem>
      </PanelSectionRow>
    );
  });
}

function Content() {
  const visible = useQuickAccessVisible();
  const [answer, setAnswer] = useState<StatusAnswer>();
  const [busy, setBusy] = useState(false);
  const refresh = useCallback(async () => setAnswer(await fetchStatus(lang)), []);

  // The panel stays mounted while the menu is closed: look again each time it is opened.
  useEffect(() => {
    if (visible) void refresh();
  }, [visible, refresh]);

  const run = async (work: () => Promise<Answer>, done: string) => {
    setBusy(true);
    try {
      const result = await work();
      toaster.toast({ title: "Spielstand", body: result.ok ? done : trouble(lang, result) });
      await refresh();
    } finally {
      setBusy(false);
    }
  };

  const status = answer?.status;
  if (!status)
    return (
      <PanelSection>
        <PanelSectionRow>
          <Field description={answer ? trouble(lang, answer) : t.loading} focusable />
        </PanelSectionRow>
      </PanelSection>
    );
  const state = stateLines(lang, status);
  return (
    <>
      {status.conflicts.length > 0 && (
        <PanelSection title={t.conflicts}>
          {status.conflicts.map((c) => (
            <ConflictRows
              key={c.game}
              conflict={c}
              busy={busy}
              onAnswer={(keep) => void run(() => answerConflict(lang, c.game, keep, c.theirs.id), t.answered)}
            />
          ))}
        </PanelSection>
      )}
      <PanelSection title={t.state}>
        <PanelSectionRow>
          <Field label={state.label} description={state.detail} focusable />
        </PanelSectionRow>
        <PanelSectionRow>
          <ButtonItem
            layout="below"
            disabled={busy || !status.online}
            onClick={() => void run(() => syncAll(lang), t.synced)}
          >
            {busy ? t.syncing : t.sync}
          </ButtonItem>
        </PanelSectionRow>
      </PanelSection>
    </>
  );
}

export default definePlugin(() => ({
  name: "Spielstand",
  titleView: <div className={staticClasses.Title}>Spielstand</div>,
  content: <Content />,
  icon: <Gamepad />,
}));
