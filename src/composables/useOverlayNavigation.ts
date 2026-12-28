import { onMounted, onUnmounted, ref, type Ref } from "vue";
import type { AdvisorContent } from "../components/overlay/AdvisorCard.vue";
import { hideOverlay } from "../lib/platform";

function hasOpenModal(): boolean {
  return !!document.querySelector("dialog[open]");
}

export function useOverlayNavigation(
  props: { desktop: boolean },
  error: Ref<string>,
  onboardingActive?: Ref<boolean>,
) {
  const advisor = ref<AdvisorContent | null>(null);
  const leftOpen = ref(false);
  const rightOpen = ref(false);
  const threadOpen = ref(false);
  const campaignMenuOpen = ref(false);

  async function hideOverlaySurface() {
    if (!props.desktop) return;

    try {
      await hideOverlay();
    } catch (cause) {
      error.value = String(cause);
    }
  }

  function dismissLayer() {
    if (campaignMenuOpen.value) {
      campaignMenuOpen.value = false;
      return;
    }

    if (advisor.value) {
      advisor.value = null;
      return;
    }

    if (threadOpen.value) {
      threadOpen.value = false;
      return;
    }

    void hideOverlaySurface();
  }

  function onBackdropClick(event: MouseEvent) {
    if (onboardingActive?.value) return;

    if (event.target !== event.currentTarget || hasOpenModal()) return;

    dismissLayer();
  }

  function onWindowKeydown(event: KeyboardEvent) {
    if (onboardingActive?.value) return;

    if (event.key === "F1") {
      event.preventDefault();
      leftOpen.value = !leftOpen.value;
      return;
    }

    if (event.key === "F2") {
      event.preventDefault();
      rightOpen.value = !rightOpen.value;
      return;
    }

    if (event.key !== "Escape" || hasOpenModal()) return;

    if (!campaignMenuOpen.value && !threadOpen.value && props.desktop) event.preventDefault();
    dismissLayer();
  }

  onMounted(() => window.addEventListener("keydown", onWindowKeydown));
  onUnmounted(() => window.removeEventListener("keydown", onWindowKeydown));

  return {
    advisor, leftOpen, rightOpen, threadOpen, campaignMenuOpen,
    onBackdropClick,
  };
}
