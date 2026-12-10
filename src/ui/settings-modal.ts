import { byId } from "../lib/dom";
import * as settings from "../lib/settings";

let onDocumentKeydown: ((event: KeyboardEvent) => void) | null = null;

function closeModal(): void {
  const root = byId<HTMLElement>("settings-modal");
  root.classList.add("hidden");
  root.setAttribute("aria-hidden", "true");
  if (onDocumentKeydown) {
    document.removeEventListener("keydown", onDocumentKeydown);
    onDocumentKeydown = null;
  }
}

function applyProfileBadges(visible: boolean): void {
  byId<HTMLElement>("profile-badges").classList.toggle("hidden", !visible);
}

export function openSettingsModal(): void {
  // Sync UI with current settings before opening
  const current = settings.getSettings();
  const autoConnect = byId<HTMLInputElement>("setting-auto-connect");
  if (autoConnect) autoConnect.checked = current.autoConnect;
  byId<HTMLInputElement>("setting-profile-badges").checked = current.showProfileBadges;

  const root = byId<HTMLElement>("settings-modal");
  root.classList.remove("hidden");
  root.setAttribute("aria-hidden", "false");

  if (!onDocumentKeydown) {
    onDocumentKeydown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        closeModal();
      }
    };
    document.addEventListener("keydown", onDocumentKeydown);
  }
}

export function bindSettingsModal(): void {
  const root = byId<HTMLElement>("settings-modal");
  const backdrop = byId<HTMLElement>("settings-modal-backdrop");
  const closeBtn = byId<HTMLButtonElement>("settings-close");

  backdrop.addEventListener("click", () => {
    closeModal();
  });

  closeBtn.addEventListener("click", () => {
    closeModal();
  });

  const autoConnect = byId<HTMLInputElement>("setting-auto-connect");
  autoConnect.addEventListener("change", () => {
    settings.updateSetting("autoConnect", autoConnect.checked);
  });

  const profileBadges = byId<HTMLInputElement>("setting-profile-badges");
  profileBadges.addEventListener("change", () => {
    settings.updateSetting("showProfileBadges", profileBadges.checked);
    applyProfileBadges(profileBadges.checked);
  });
  applyProfileBadges(settings.getSettings().showProfileBadges);

  // Modal background click
  root.addEventListener("click", (event) => {
    if (event.target === root) {
      closeModal();
    }
  });
}
