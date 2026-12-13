import { el } from "./dom";
import { icon, type IconName } from "./icons";

export function iconButton(name: IconName, label: string, onClick: () => void, cls = "") {
  const b = el("button", cls);
  b.type = "button";
  b.innerHTML = icon(name);
  b.setAttribute("aria-label", label);
  b.addEventListener("click", onClick);
  return b;
}

/** Adds a show / hide button to every password field. */
export function initPasswordToggles() {
  document.querySelectorAll<HTMLInputElement>('input[type="password"]').forEach((input) => {
    const wrap = el("div", "field");
    const btn = el("button", "eye");
    btn.type = "button";
    const paint = () => {
      const hidden = input.type === "password";
      btn.innerHTML = icon(hidden ? "eye" : "eye-off");
      btn.setAttribute("aria-label", hidden ? "Show" : "Hide");
    };
    btn.addEventListener("click", () => {
      input.type = input.type === "password" ? "text" : "password";
      paint();
    });
    input.form?.addEventListener("reset", () => {
      input.type = "password";
      paint();
    });
    input.replaceWith(wrap);
    wrap.append(input, btn);
    paint();
  });
}
