import * as backend from "../api/backend";
import { formatBitrate, formatBytes } from "../lib/format";
import { byId } from "../lib/dom";
import { session } from "../state/session";
import { t } from "../i18n";
import {
  getSessionTrafficBase,
  setSessionTrafficBase,
  clearSessionTrafficBase,
} from "../lib/ui-store";
import type { VpnIfaceTraffic } from "../types/ipc";

/**
 * Coefficient de lissage EWMA.  0.4 = bon équilibre réactivité / lisibilité.
 * Un α plus faible (ex. 0.2) lisse davantage ; plus élevé (ex. 0.6) réagit plus vite.
 */
const ALPHA = 0.4;

function clearTrafficUI(): void {
  byId<HTMLElement>("stat-down").textContent = "—";
  byId<HTMLElement>("stat-up").textContent = "—";
  byId<HTMLElement>("stat-iface").textContent = `${t("stats.interface")}: —`;
  byId<HTMLElement>("stat-total-down").textContent = "—";
  byId<HTMLElement>("stat-total-up").textContent = "—";
}

function resetTrafficSession(): void {
  session.lastTrafficSample = null;
  session.smoothedRxBps = null;
  session.smoothedTxBps = null;
  if (session.sessionTrafficBase !== null) {
    // La session vient de se terminer : on efface la base persistée
    clearSessionTrafficBase();
  }
  session.sessionTrafficBase = null;
}

/**
 * Base RX/TX de la session : celle persistée si elle correspond au profil connecté
 * (survie à un redémarrage de la GUI), sinon l'échantillon courant.
 */
function loadSessionBase(sample: VpnIfaceTraffic): { rx: number; tx: number } {
  const activeProfile = session.lastActiveProfile?.trim() ?? "";
  const current = { rx: sample.rxBytes, tx: sample.txBytes };
  if (!activeProfile) {
    return current;
  }
  const persisted = getSessionTrafficBase();
  if (persisted?.profilePath === activeProfile && persisted.rx <= current.rx && persisted.tx <= current.tx) {
    return { rx: persisted.rx, tx: persisted.tx };
  }
  setSessionTrafficBase({ profilePath: activeProfile, ...current });
  return current;
}

/** Débit instantané depuis l'échantillon précédent, ou `null` si aucun delta n'est mesurable. */
function takeRateSample(sample: VpnIfaceTraffic): { rx: number; tx: number } | null {
  const now = Date.now() / 1000;
  const last = session.lastTrafficSample;
  session.lastTrafficSample = { t: now, rx: sample.rxBytes, tx: sample.txBytes };

  if (!last || now - last.t <= 0.05) {
    return null;
  }
  const dt = now - last.t;
  return {
    rx: Math.max(0, sample.rxBytes - last.rx) / dt,
    tx: Math.max(0, sample.txBytes - last.tx) / dt,
  };
}

function ewma(previous: number | null, next: number): number {
  return previous === null ? next : ALPHA * next + (1 - ALPHA) * previous;
}

function showRates(rate: { rx: number; tx: number } | null): void {
  if (rate) {
    session.smoothedRxBps = ewma(session.smoothedRxBps, rate.rx);
    session.smoothedTxBps = ewma(session.smoothedTxBps, rate.tx);
  }
  byId<HTMLElement>("stat-down").textContent = formatBitrate(session.smoothedRxBps ??= 0);
  byId<HTMLElement>("stat-up").textContent = formatBitrate(session.smoothedTxBps ??= 0);
}

function isActiveProfileSelected(): boolean {
  const selected = byId<HTMLInputElement>("profile-path").value.trim();
  return selected.length > 0 && selected === session.lastActiveProfile?.trim();
}

export async function refreshTrafficStats(): Promise<void> {
  if (session.lastKnownStatus !== "connected") {
    resetTrafficSession();
    clearTrafficUI();
    return;
  }

  try {
    const sample = await backend.apiVpnIfaceTraffic();
    const base = (session.sessionTrafficBase ??= loadSessionBase(sample));
    const rate = takeRateSample(sample);

    if (!isActiveProfileSelected()) {
      clearTrafficUI();
      return;
    }

    const iface = sample.iface === "—" ? t("stats.interface.none") : sample.iface;
    byId<HTMLElement>("stat-iface").textContent = `${t("stats.interface")}: ${iface}`;
    showRates(rate);
    byId<HTMLElement>("stat-total-down").textContent = formatBytes(Math.max(0, sample.rxBytes - base.rx));
    byId<HTMLElement>("stat-total-up").textContent = formatBytes(Math.max(0, sample.txBytes - base.tx));
  } catch {
    clearTrafficUI();
  }
}
