import { $ } from "../core/dom";

/** Shows a new token once. Resolves when the user confirms they saved it. */
export function revealToken(token: string): Promise<void> {
  const dialog = $<HTMLDialogElement>("token-dialog");
  $<HTMLInputElement>("token-out").value = token;
  return new Promise((resolve) => {
    dialog.addEventListener("close", () => resolve(), { once: true });
    dialog.showModal();
  });
}

export function initToken() {
  const dialog = $<HTMLDialogElement>("token-dialog");
  dialog.addEventListener("cancel", (e) => e.preventDefault()); // closing by accident would lose the token
  $("token-done").addEventListener("click", () => dialog.close());
  $("token-copy").addEventListener("click", () => {
    const input = $<HTMLInputElement>("token-out");
    input.select();
    void navigator.clipboard?.writeText(input.value).catch(() => document.execCommand("copy"));
  });
}
