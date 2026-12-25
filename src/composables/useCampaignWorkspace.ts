import { computed, ref } from "vue";
import { chatSaveDraft, type DraftTarget, type Workspace } from "../lib/campaigns";

export function useCampaignWorkspace(resetPreview: () => void) {
  const workspace = ref<Workspace | null>(null);
  const draft = ref("");

  const activeChat = computed(() =>
    workspace.value?.chats.find((chat) => chat.id === workspace.value?.chatId),
  );
  const target = computed<DraftTarget | null>(() => {
    const chat = activeChat.value;
    if (!chat) return null;

    return { campaignId: chat.campaignId, chatId: chat.id, generation: chat.draftGeneration };
  });
  const dirty = computed(() => !!activeChat.value && activeChat.value.draft !== draft.value);

  function applyWorkspace(value: Workspace, preserveDraft = false) {
    const previous = target.value;
    resetPreview();
    workspace.value = value;

    const current = target.value;
    if (
      preserveDraft && previous && current &&
      previous.campaignId === current.campaignId &&
      previous.chatId === current.chatId &&
      previous.generation === current.generation
    ) return;

    draft.value = activeChat.value?.draft ?? "";
  }

  async function saveDraft() {
    const chat = activeChat.value;
    if (!chat || !dirty.value) return;

    applyWorkspace(await chatSaveDraft(chat.campaignId, chat.id, chat.revision, draft.value));
  }

  async function changeSelection(select: () => Promise<Workspace>) {
    // Creating a campaign also changes the persisted selection.
    await saveDraft();
    applyWorkspace(await select());
  }

  return { workspace, draft, activeChat, target, dirty, applyWorkspace, saveDraft, changeSelection };
}
