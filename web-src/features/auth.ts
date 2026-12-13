import type { AuthStatus } from "../../types";
import { $, guard } from "../core/dom";
import { pub } from "../core/api";
import { navigate } from "../core/router";
import { state } from "../core/store";
import { revealToken } from "./token";

/** Shows the login screen. Offers setup on first run and registration when the admin allows it. */
export async function showLogin() {
  $("app").hidden = true;
  $("login").hidden = false;
  try {
    const status = await pub<AuthStatus>("/status");
    $("login-form").hidden = status.setup;
    $("setup-btn").hidden = !status.setup;
    $("register-btn").hidden = status.setup || !status.registration;
  } catch {
    // keep the plain login form
  }
}

export function logout() {
  state.token = "";
  state.me = null;
  state.bots = [];
  state.selected = null;
  localStorage.removeItem("token");
  $<HTMLInputElement>("token").value = "";
  void showLogin();
  navigate("/login", true);
}

export function initAuth(onToken: (token: string) => void) {
  $("login-form").addEventListener("submit", (e) => {
    e.preventDefault();
    onToken($<HTMLInputElement>("token").value.trim().toLowerCase());
  });

  const create = (path: "/setup" | "/register") => async () => {
    const { token } = await pub<{ token: string }>(path, "POST");
    await revealToken(token);
    onToken(token);
  };
  $("setup-btn").addEventListener("click", () => void guard(create("/setup")()));
  $("register-btn").addEventListener("click", () => void guard(create("/register")()));
}
