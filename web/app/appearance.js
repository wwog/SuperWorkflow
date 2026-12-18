import { useSyncExternalStore } from "react";

const system = window.matchMedia("(prefers-color-scheme: dark)");

function preference() {
  return document.documentElement.dataset.theme || "system";
}

function apply(value) {
  const root = document.documentElement;
  if (value === "light" || value === "dark") root.dataset.theme = value;
  else delete root.dataset.theme;
  window.dispatchEvent(new Event("appearancechange"));
}

function resolveTheme(mode, dark) {
  return mode === "system" ? (dark ? "dark" : "light") : mode;
}

let ripple;

function clearRipple() {
  ripple = null;
  const root = document.documentElement;
  root.classList.remove("themeRipple");
  root.style.removeProperty("--ripple-origin");
  root.style.removeProperty("--ripple-radius");
}

export function setAppearance(value, event) {
  const current = preference();
  if (current === value && !ripple) return;
  if (ripple) {
    ripple.skipTransition();
    clearRipple();
  }
  localStorage.setItem("appearance", value);
  if (
    !document.startViewTransition ||
    window.matchMedia("(prefers-reduced-motion: reduce)").matches ||
    resolveTheme(current, system.matches) === resolveTheme(value, system.matches)
  ) {
    apply(value);
    return;
  }

  // Keyboard activation has no pointer coordinates.
  const rect = event.currentTarget.getBoundingClientRect();
  const x = event.detail ? event.clientX : rect.left + rect.width / 2;
  const y = event.detail ? event.clientY : rect.top + rect.height / 2;
  const radius = Math.ceil(Math.hypot(
    Math.max(x, window.innerWidth - x),
    Math.max(y, window.innerHeight - y),
  ));
  const root = document.documentElement;
  const transition = document.startViewTransition(() => {
    if (ripple !== transition) return;
    root.classList.add("themeRipple");
    root.style.setProperty("--ripple-origin", `${x}px ${y}px`);
    root.style.setProperty("--ripple-radius", `${radius}px`);
    apply(value);
  });
  ripple = transition;
  transition.finished.then(() => {
    if (ripple === transition) clearRipple();
  });
}

window.addEventListener("storage", (event) => {
  if (event.key === "appearance" || event.key === null) apply(event.newValue);
});

function subscribe(listener) {
  system.addEventListener("change", listener);
  window.addEventListener("appearancechange", listener);
  return () => {
    system.removeEventListener("change", listener);
    window.removeEventListener("appearancechange", listener);
  };
}

export function useAppearance() {
  const mode = useSyncExternalStore(subscribe, preference);
  const dark = useSyncExternalStore(subscribe, () => system.matches);
  return {
    mode,
    theme: resolveTheme(mode, dark),
  };
}
