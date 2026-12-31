import { useEffect, useLayoutEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

/** Keeps the user here until the outcome is known, which would otherwise be lost. */
export function Busy() {
  const { t } = useTranslation();
  const dialog = useRef<HTMLDialogElement>(null);
  const done = useRef(false);
  useEffect(() => dialog.current?.showModal(), []);
  // Closed before it is removed, or the browser does not give the focus back.
  useLayoutEffect(() => {
    const shown = dialog.current;
    done.current = false;
    return () => {
      done.current = true;
      shown?.close();
    };
  }, []);
  return (
    <dialog
      ref={dialog}
      aria-label={t("backup.busy")}
      className="dialog m-auto p-6"
      onCancel={(event) => event.preventDefault()}
      // Pressing Escape twice closes it all the same.
      onClose={() => !done.current && dialog.current?.showModal()}
    >
      {t("backup.busy")}
    </dialog>
  );
}
