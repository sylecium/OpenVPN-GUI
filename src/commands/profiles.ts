import { open } from "@tauri-apps/plugin-dialog";
import * as backend from "../api/backend";
import { byId } from "../lib/dom";
import { setFeedback } from "../ui/feedback";
import { refreshServerMetaForProfile, resetServerMetaEmpty } from "../ui/server-meta-view";
import { refreshRecentProfiles, syncVpnSidebarFromProfilePath } from "../sync/profiles";
import { refreshStatus } from "../sync/status";
import { session } from "../state/session";
import { t } from "../i18n";

/** Saves the files to the list and selects the first one. */
export async function importProfiles(paths: string[]): Promise<void> {
  if (paths.length === 0) {
    return;
  }
  try {
    // Sequential: each upsert rewrites the whole catalog file.
    for (const path of paths) {
      await backend.apiUpsertRecentProfile(path);
    }
    byId<HTMLInputElement>("profile-path").value = paths[0]!;
    await refreshRecentProfiles();
    setFeedback(
      paths.length === 1 ? t("feedback.profileSaved") : t("feedback.profilesSaved") + paths.length,
    );
  } catch (error) {
    setFeedback(String(error), true);
  }
}

export async function browseForProfile(): Promise<void> {
  if (session.isBusy) {
    return;
  }
  try {
    const selected = await open({
      multiple: true,
      directory: false,
      title: t("dialog.browseTitle"),
      filters: [{ name: "OpenVPN", extensions: ["ovpn", "conf"] }],
    });
    if (selected) {
      await importProfiles(selected);
    }
  } catch (error) {
    setFeedback(String(error), true);
  }
}

export async function removeProfileFromRecents(profilePath: string): Promise<void> {
  try {
    await backend.apiRemoveRecentProfile(profilePath);
    setFeedback(t("feedback.profileRemoved"));
    if (byId<HTMLInputElement>("profile-path").value === profilePath) {
      byId<HTMLInputElement>("profile-path").value = "";
    }
    await refreshRecentProfiles();
    await refreshStatus();
  } catch (error) {
    setFeedback(String(error), true);
  }
}

export function onServerSelectChange(value: string): void {
  byId<HTMLInputElement>("profile-path").value = value;
  
  // Synchronise le select caché pour que syncContentVisibility trouve le bon label
  const select = byId<HTMLSelectElement>("server-select");
  if (select.value !== value) {
    select.value = value;
  }

  if (value) {
    refreshServerMetaForProfile(value);
    setFeedback(t("feedback.profileSelected"));
  } else {
    resetServerMetaEmpty();
  }
  syncVpnSidebarFromProfilePath();
}

