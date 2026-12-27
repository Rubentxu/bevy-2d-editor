/**
 * TASK-529 (DIST-10) — install/update detection for the PWA bundle.
 *
 * Registration is production-only (the Vite dev server must never
 * cache dev modules) and secure-context-only; anywhere else the
 * editor keeps its normal web route. State is a tiny external
 * store read by `<PwaStatus>` via `useSyncExternalStore`.
 *
 * Update honesty: a waiting service worker is only ever activated
 * by `applyWaitingUpdate()`, which runs from the user's explicit
 * click on "Update now". That click is also the consent recorded
 * in the App-level beforeunload guard's sessionStorage bypass
 * (`bevy2d:allow-unload`, TASK-151), so a reload with unsaved work
 * happens only after the banner warned about it — never silently.
 * Dismissing is remembered per waiting buildId for this tab
 * session; the old version keeps serving coherently meanwhile.
 */

interface InstallPromptLikeEvent extends Event {
  prompt(): Promise<void>;
  userChoice: Promise<{ outcome: "accepted" | "dismissed" }>;
}

export interface PwaStatusSnapshot {
  standalone: boolean;
  installAvailable: boolean;
  updateAvailable: boolean;
  currentBuildId: string | null;
  waitingBuildId: string | null;
}

const DISMISSED_KEY = "bevy2d:pwa-dismissed-update";
const UPDATE_CHECK_INTERVAL_MS = 60 * 60 * 1000;

let snapshot: PwaStatusSnapshot = {
  standalone: false,
  installAvailable: false,
  updateAvailable: false,
  currentBuildId: null,
  waitingBuildId: null,
};

const listeners = new Set<() => void>();
let registration: ServiceWorkerRegistration | null = null;
let deferredInstallPrompt: InstallPromptLikeEvent | null = null;
let reloadConsented = false;
let reloadDone = false;
let registered = false;

function setSnapshot(patch: Partial<PwaStatusSnapshot>): void {
  const next = { ...snapshot, ...patch };
  if (
    next.standalone === snapshot.standalone &&
    next.installAvailable === snapshot.installAvailable &&
    next.updateAvailable === snapshot.updateAvailable &&
    next.currentBuildId === snapshot.currentBuildId &&
    next.waitingBuildId === snapshot.waitingBuildId
  ) {
    return;
  }
  snapshot = next;
  for (const listener of listeners) listener();
}

export function subscribePwaStatus(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function getPwaStatus(): PwaStatusSnapshot {
  return snapshot;
}

function dismissedWaitingId(): string | null {
  try {
    return window.sessionStorage.getItem(DISMISSED_KEY);
  } catch {
    return null;
  }
}

function askWorkerBuildId(worker: ServiceWorker): Promise<string | null> {
  return new Promise((resolve) => {
    const channel = new MessageChannel();
    const timer = window.setTimeout(() => resolve(null), 2_000);
    channel.port1.onmessage = (event: MessageEvent) => {
      window.clearTimeout(timer);
      const id = (event.data as { buildId?: unknown } | null)?.buildId;
      resolve(typeof id === "string" ? id : null);
    };
    worker.postMessage({ type: "GET_BUILD_ID" }, [channel.port2]);
  });
}

async function refreshWaitingState(): Promise<void> {
  if (!registration?.waiting) return;
  const waitingBuildId = await askWorkerBuildId(registration.waiting);
  const dismissed = dismissedWaitingId();
  setSnapshot({
    waitingBuildId,
    updateAvailable:
      dismissed === null || dismissed !== (waitingBuildId ?? "__unknown__"),
  });
}

export function registerPwa(): void {
  if (registered) return;
  registered = true;
  if (!import.meta.env.PROD) return;
  if (typeof window === "undefined") return;
  if (!("serviceWorker" in navigator) || !window.isSecureContext) return;
  if (!navigator.serviceWorker) return;

  const standalone =
    window.matchMedia("(display-mode: standalone)").matches ||
    (navigator as Navigator & { standalone?: boolean }).standalone === true;
  setSnapshot({ standalone });

  window.addEventListener("beforeinstallprompt", (event) => {
    event.preventDefault();
    deferredInstallPrompt = event as InstallPromptLikeEvent;
    if (!snapshot.standalone) setSnapshot({ installAvailable: true });
  });
  window.addEventListener("appinstalled", () => {
    deferredInstallPrompt = null;
    setSnapshot({ installAvailable: false, standalone: true });
  });

  navigator.serviceWorker.addEventListener("controllerchange", () => {
    if (reloadConsented && !reloadDone) {
      reloadDone = true;
      window.location.reload();
    }
  });

  void navigator.serviceWorker
    .register("/sw.js")
    .then(async (reg) => {
      registration = reg;
      // The running bundle's own identity (network-only through
      // the SW by design, served no-cache; see sw.template.js).
      try {
        const res = await fetch("/build-identity.json", { cache: "no-cache" });
        if (res.ok) {
          const body = (await res.json()) as { buildId?: unknown };
          if (typeof body.buildId === "string") {
            setSnapshot({ currentBuildId: body.buildId });
          }
        }
      } catch {
        /* offline first paint: identity stays unknown, update flow unaffected */
      }
      await refreshWaitingState();
      reg.addEventListener("updatefound", () => {
        const installing = reg.installing;
        if (!installing) return;
        installing.addEventListener("statechange", () => {
          if (installing.state === "installed") void refreshWaitingState();
        });
      });
      const triggerUpdateCheck = () => {
        void reg.update().catch(() => {
          /* offline or transient: the next check retries */
        });
      };
      window.addEventListener("online", triggerUpdateCheck);
      window.setInterval(triggerUpdateCheck, UPDATE_CHECK_INTERVAL_MS);
      triggerUpdateCheck();
    })
    .catch((error: unknown) => {
      // No UI: an unsupported/blocked SW leaves the normal web
      // route intact. The failure stays visible in the console.
      console.warn(
        "[pwa] service worker registration failed; continuing as normal web app",
        error,
      );
    });
}

export async function promptInstall(): Promise<void> {
  const promptEvent = deferredInstallPrompt;
  if (!promptEvent) return;
  deferredInstallPrompt = null;
  setSnapshot({ installAvailable: false });
  try {
    await promptEvent.prompt();
    await promptEvent.userChoice;
  } catch {
    /* the browser declined; a later beforeinstallprompt may re-offer */
  }
}

/**
 * User-consented activation of the waiting worker. Sets the
 * TASK-151 beforeunload bypass because the click itself is the
 * consent the banner describes; `controllerchange` then reloads
 * exactly once. If nothing is waiting (e.g. it already activated
 * when the last tab closed), reload straight away.
 */
export function applyWaitingUpdate(): void {
  reloadConsented = true;
  try {
    window.sessionStorage.setItem("bevy2d:allow-unload", "1");
  } catch {
    /* storage unavailable: the beforeunload guard still applies */
  }
  const waiting = registration?.waiting;
  if (waiting) {
    waiting.postMessage({ type: "SKIP_WAITING" });
  } else {
    reloadDone = true;
    window.location.reload();
  }
}

export function dismissWaitingUpdate(): void {
  try {
    window.sessionStorage.setItem(
      DISMISSED_KEY,
      snapshot.waitingBuildId ?? "__unknown__",
    );
  } catch {
    /* dismissal lasts this page view only */
  }
  setSnapshot({ updateAvailable: false });
}
