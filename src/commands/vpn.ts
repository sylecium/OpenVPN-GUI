import { session } from "../state/session";
import { setFeedback, setBusyState } from "../ui/feedback";
import * as backend from "../api/backend";
import { refreshRecentProfiles } from "../sync/profiles";
import { refreshHistory } from "../sync/history";
import { refreshStatus, selectedProfileStatus } from "../sync/status";
import { byId } from "../lib/dom";
import { t } from "../i18n";

async function connect(): Promise<void> {
  if (session.isBusy) {
    return;
  }
  const profilePath = byId<HTMLInputElement>("profile-path").value.trim();
  if (!profilePath) {
    setFeedback(t("feedback.selectProfile"), true);
    return;
  }

  try {
    setBusyState(true);
    const message = await backend.apiVpnConnect(profilePath);
    setFeedback(message);
    session.lastTrafficSample = null;
    await refreshRecentProfiles();
    await refreshHistory();
    await refreshStatus();
  } catch (error) {
    setFeedback(String(error), true);
    await refreshStatus();
  } finally {
    setBusyState(false);
  }
}

async function disconnect(): Promise<void> {
  if (session.isBusy) {
    return;
  }
  try {
    setBusyState(true);
    const message = await backend.apiVpnDisconnect();
    setFeedback(message);
    session.lastTrafficSample = null;
    await refreshHistory();
    await refreshStatus();
  } catch (error) {
    console.error("[openvpn-gui][disconnect] erreur:", error);
    setFeedback(String(error), true);
  } finally {
    setBusyState(false);
  }
}

export async function onPowerClick(): Promise<void> {
  const status = selectedProfileStatus();
  if (status === "connected" || status === "connecting") {
    await disconnect();
  } else {
    await connect();
  }
}
