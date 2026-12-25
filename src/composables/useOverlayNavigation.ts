import { onMounted, onUnmounted, ref, type Ref } from "vue";
import { hideOverlay } from "../lib/platform";

function hasOpenModal(): boolean {
  return !!document.querySelector("dialog[open]");
}

export function useOverlayNavigation(props: { desktop: boolean }, error: Ref<string>) {
  const leftOpen = ref(true);
  const rightOpen = ref(true);
  const threadOpen = ref(false);
  const campaignMenuOpen = ref(false);
  const addingChat = ref(false);
  const newChatTitle = ref("");

  function cancelNewChat() {
    addingChat.value = false;
    newChatTitle.value = "";
  }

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

    if (threadOpen.value) {
      threadOpen.value = false;
      return;
    }

    void hideOverlaySurface();
  }

  function onBackdropClick(event: MouseEvent) {
    if (event.target !== event.currentTarget || hasOpenModal()) return;

    dismissLayer();
  }

  function onWindowKeydown(event: KeyboardEvent) {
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

    if (addingChat.value) return cancelNewChat();

    if (!campaignMenuOpen.value && !threadOpen.value && props.desktop) event.preventDefault();
    dismissLayer();
  }

  onMounted(() => window.addEventListener("keydown", onWindowKeydown));
  onUnmounted(() => window.removeEventListener("keydown", onWindowKeydown));

  return {
    leftOpen, rightOpen, threadOpen, campaignMenuOpen, addingChat, newChatTitle,
    cancelNewChat, onBackdropClick,
  };
}
