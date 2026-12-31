import { Mic } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ListeningPanel } from "../speech/listening-panel";
import { useListening } from "../speech/use-speech";
import type { SpeechModelState } from "../speech/use-speech-model";
import { type Action, search } from "./actions";
import { useUnderstood } from "./understand";

/** What fits into the field. */
const LONGEST = 200;

interface Props {
  actions: Action[];
  speech: SpeechModelState;
  onClose: () => void;
}

/** Finds an action by typing or speaking and runs it. Only mounted while it is open. */
export function Palette({ actions, speech, onClose }: Props) {
  const { t, i18n } = useTranslation();
  const dialog = useRef<HTMLDialogElement>(null);
  const [query, setQuery] = useState("");
  // By ID, because modules may be added to the list while it is shown.
  const [chosen, setChosen] = useState<string>();
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  // As if it had been typed. Nothing runs until the user picks it.
  const listening = useListening("command", speech, (text) => {
    // Models end a sentence with a dot, and no command has one.
    if (text) {
      setQuery(text.replace(/[.!?…]+$/, "").slice(0, LONGEST));
      setChosen(undefined);
    }
    input.current?.focus();
  });
  const understood = useUnderstood(query, i18n.resolvedLanguage ?? "en");
  const matching = search(actions, query);
  // After the others, so that an answer never changes what Enter does.
  const suggested = (understood?.actions ?? []).flatMap((id) => {
    const action = actions.find((action) => action.id === id);
    return action && !matching.includes(action) ? [action] : [];
  });
  const found = [...matching, ...suggested];
  const status = found.length
    ? { text: t("palette.count", { count: found.length }), visible: false }
    : understood && {
        text: t(understood.negated ? "palette.negated" : "palette.none"),
        visible: true,
      };
  // Until Qore has answered, the last one stays: a screen reader would read every change.
  const [said, setSaid] = useState(status);
  if (status && status.text !== said?.text) setSaid(status);
  const index = Math.max(
    0,
    found.findIndex((action) => action.id === chosen),
  );
  const current = found[index];
  const option = (action: Action) => `${id}-${action.id}`;

  // Modal, so the browser focuses the input, keeps the focus inside and gives it back afterwards.
  useEffect(() => dialog.current?.showModal(), []);
  useEffect(() => {
    if (current)
      document.getElementById(`${id}-${current.id}`)?.scrollIntoView?.({ block: "nearest" });
  }, [id, current]);

  function run(action: Action) {
    // First, because it moves the focus back, and the action may move it on.
    dialog.current?.close();
    onClose(); // At once: the event of the dialog comes later.
    action.run();
  }

  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: Escape closes it
    <dialog
      ref={dialog}
      aria-label={t("palette.title")}
      className="dialog mx-auto mt-24 w-full max-w-2xl p-0"
      onClose={onClose}
      onClick={(event) => event.target === dialog.current && dialog.current.close()}
    >
      <input
        ref={input}
        type="text"
        role="combobox"
        aria-label={t("palette.label")}
        aria-expanded={found.length > 0}
        aria-controls={id}
        aria-autocomplete="list"
        aria-activedescendant={current && option(current)}
        placeholder={t("palette.label")}
        autoComplete="off"
        spellCheck={false}
        maxLength={LONGEST}
        className="w-full border-border border-b bg-transparent px-5 py-4 text-lg outline-none"
        value={query}
        onChange={(event) => {
          setQuery(event.target.value);
          setChosen(undefined);
        }}
        onKeyDown={(event) => {
          // Enter also ends the writing of a character in some languages.
          if (event.nativeEvent.isComposing) return;
          const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
          if (step && found.length > 0) {
            event.preventDefault();
            setChosen(found[(index + step + found.length) % found.length]?.id);
          } else if (event.key === "Enter" && current && !listening.active) {
            event.preventDefault();
            // Still held from the button that ended the listening.
            if (!event.repeat) run(current);
          }
        }}
      />
      {speech.installed && (
        <div className="border-border border-b">
          {!listening.active && (
            <button type="button" className="button-quiet m-2" onClick={listening.start}>
              <Mic aria-hidden="true" size={18} />
              {t("speech.speak")}
            </button>
          )}
          <div className="px-5">
            <ListeningPanel listening={listening} />
          </div>
        </div>
      )}
      <p role="status" className={said?.visible ? "px-4 py-3 text-muted" : "sr-only"}>
        {said?.text}
      </p>
      <div
        id={id}
        role="listbox"
        aria-label={t("palette.title")}
        className="max-h-96 overflow-auto p-2"
      >
        {found.map((action) => (
          // biome-ignore lint/a11y/useKeyWithClickEvents: the keys are handled in the input
          <div
            key={action.id}
            id={option(action)}
            role="option"
            tabIndex={-1}
            aria-selected={action === current}
            className="group flex min-h-11 cursor-pointer items-center gap-3 rounded-md px-3 py-1.5 hover:bg-surface aria-selected:bg-surface"
            onClick={() => run(action)}
          >
            <span
              aria-hidden="true"
              className="h-3.5 w-2.5 flex-none rounded-[1px_5px_1px_5px] group-aria-selected:bg-foreground"
            />
            <span className="truncate">{action.title}</span>
          </div>
        ))}
      </div>
    </dialog>
  );
}
