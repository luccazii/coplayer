import type { AdvisorContent } from "../components/overlay/AdvisorCard.vue";
import { computed, onUnmounted, ref, type Ref } from "vue";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { t } from "../i18n";
import type { AttachmentPolicy } from "../lib/attachments";
import { chatCapture, type ChatCaptureEvent, type DraftTarget, type Workspace } from "../lib/campaigns";
import type { AppInfo } from "../lib/desktop";
import { platformStatus, type PlatformStatus } from "../lib/platform";

interface CaptureContext {
  showAdvisor: (card: AdvisorContent) => void;
  workspace: Ref<Workspace | null>;
  target: Readonly<Ref<DraftTarget | null>>;
  error: Ref<string>;
  notice: Ref<string>;
}

export function useOverlayCapture(
  props: { desktop: boolean; info: AppInfo | null },
  { workspace, target, error, notice, showAdvisor }: CaptureContext,
) {
  const platform = ref<PlatformStatus | null>(null);
  const policy = ref<AttachmentPolicy | null>(null);
  const capturing = ref(false);
  let platformRevision = 0;
  let disposed = false;
  const subscriptions: UnlistenFn[] = [];

  const atAttachmentLimit = computed(
    () => !policy.value || (workspace.value?.attachments.length ?? 0) >= policy.value.maxAttachments,
  );
  const captureStatusReady = computed(
    () =>
      !!platform.value?.supported &&
      !!platform.value.permissionGranted &&
      (platform.value.captureMode === "display" || !!platform.value.selected),
  );
  const canCaptureNow = computed(
    () => props.desktop && captureStatusReady.value && !!target.value && !atAttachmentLimit.value,
  );

  const windowLabel = computed(() => {
    const name = platform.value?.selected?.appName ?? "";
    if (platform.value?.autoDetected) return t("overlay.capture.autoSuffix", { name });

    return name;
  });

  const captureStatusLabel = computed(() => {
    if (capturing.value) return t("overlay.capture.mcpCapturing");

    if (props.info?.platform === "linux" && !platform.value?.permissionGranted) {
      return t("overlay.capture.linuxUnavailable");
    }

    if (!platform.value?.supported) return t("overlay.capture.selectWindow");

    if (!platform.value.permissionGranted) return t("overlay.capture.allowPermission");

    if (platform.value.captureMode === "display") return t("overlay.capture.fullDisplay");

    if (platform.value.selected) return windowLabel.value;

    return t("overlay.capture.selectWindow");
  });

  const captureShortcutLabel = computed(() => {
    if (platform.value?.captureShortcut) return platform.value.captureShortcut;

    if (props.info?.platform === "linux" || props.info?.platform === "windows") return "Ctrl+Shift+9";

    return "⌘⇧9";
  });

  const cameraTooltip = computed(() => {
    if (!props.desktop || !platform.value?.supported) {
      return t("overlay.capture.tooltipConfigure");
    }

    if (!platform.value.permissionGranted) {
      return t("overlay.capture.tooltipPermission");
    }

    if (atAttachmentLimit.value) {
      return t("overlay.capture.tooltipLimit");
    }

    if (platform.value.captureMode === "display") {
      return t("overlay.capture.tooltipDisplay", { shortcut: captureShortcutLabel.value });
    }

    if (platform.value.selected) {
      return t("overlay.capture.tooltipWindow", {
        window: windowLabel.value,
        shortcut: captureShortcutLabel.value,
      });
    }

    return t("overlay.capture.tooltipSelectWindow");
  });

  function rememberCapture({ target: origin, attachment }: ChatCaptureEvent) {
    error.value = "";

    const current = target.value;
    if (
      !workspace.value || !current || current.chatId !== origin.chatId ||
      current.campaignId !== origin.campaignId || current.generation !== origin.generation
    ) {
      notice.value = t("overlay.capture.noticeOrigin");
      return;
    }

    const attachments = workspace.value.attachments;
    if (!attachments.some((item) => item.id === attachment.id)) attachments.push(attachment);

    notice.value = t("overlay.capture.noticeDraft");
  }

  async function captureDraft() {
    if (!target.value) return;

    const destination = { ...target.value };
    rememberCapture({ target: destination, attachment: await chatCapture(destination) });
  }

  async function refreshPlatform() {
    if (!props.desktop || disposed) return;

    const revision = ++platformRevision;
    try {
      const status = await platformStatus();
      if (!disposed && revision === platformRevision) platform.value = status;
    } catch (cause) {
      if (!disposed && revision === platformRevision) error.value = String(cause);
    }
  }

  function releaseSubscriptions() {
    for (const stop of subscriptions.splice(0)) stop();
  }

  async function listenForOverlayEvents() {
    const webview = getCurrentWebviewWindow();
    const listeners = [
      () => webview.listen<ChatCaptureEvent>("chat-capture", (event) => rememberCapture(event.payload)),
      () => webview.listen<string>("chat-capture-error", (event) => { error.value = event.payload; }),
      () => webview.listen<string>("platform-error", (event) => { error.value = event.payload; }),
      () => webview.listen<AdvisorContent>("advisor-content", ({ payload }) => showAdvisor(payload)),
      () => webview.listen<boolean>("mcp-capturing", (event) => { capturing.value = event.payload; }),
      () => webview.listen("platform-updated", () => { void refreshPlatform(); }),
    ];

    for (const listen of listeners) {
      const stop = await listen();
      if (disposed) return stop();

      subscriptions.push(stop);
    }
  }

  onUnmounted(() => {
    disposed = true;
    releaseSubscriptions();
  });

  return {
    platform, policy, captureStatusReady, captureStatusLabel, cameraTooltip,
    atAttachmentLimit, canCaptureNow, captureDraft, refreshPlatform,
    listenForOverlayEvents, releaseSubscriptions,
  };
}
