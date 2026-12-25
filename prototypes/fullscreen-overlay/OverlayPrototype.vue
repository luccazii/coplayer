<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from "vue";
import Icon from "./Icon.vue";
import atlasUrl from "./assets/atlas.svg";
import markUrl from "./assets/mark.svg";

type Attachment = { id: number; title: string };
type Message = { id: number; text: string; attachments: Attachment[] };
type Session = { id: number; title: string; category: string; draft: string; attachments: Attachment[]; messages: Message[]; fixture?: string };
const sessions = ref<Session[]>([
  { id: 1, title: "Os primeiros passos da indústria", category: "Hoje", fixture: "economy", draft: "", attachments: [], messages: [] },
  { id: 2, title: "Parceiros para o comércio", category: "Hoje", fixture: "trade", draft: "", attachments: [], messages: [] },
  { id: 3, title: "Um país, muitas prioridades", category: "Anteriormente", fixture: "politics", draft: "", attachments: [], messages: [] },
]);
const fixtures: Record<string, { question: string; heading: string; intro: string; options: { title: string; text: string; note: string }[]; conclusion: string; pin: string }> = {
  economy: {
    question: "Quero industrializar o Brasil sem comprometer o orçamento. Por onde começo?",
    heading: "Crescer, sem dar um passo maior que o orçamento.",
    intro: "Sua prioridade é desenvolver a indústria, preservando espaço para financiar esse crescimento. Eu compararia dois caminhos antes de ampliar a construção.",
    options: [
      { title: "Consolidar a base", text: "Revisar os custos dos insumos e a fila atual antes de expandir.", note: "Favorece a estabilidade do orçamento." },
      { title: "Acelerar a expansão", text: "Investir em mais capacidade, se a reserva e o saldo comportarem.", note: "Favorece o ritmo de industrialização." },
    ],
    conclusion: "Falta confirmar o saldo semanal e o custo da construção. Uma captura do orçamento ajuda a comparar esses caminhos com segurança.",
    pin: "Conferir saldo semanal e custo da construção antes de ampliar a fila.",
  },
  trade: {
    question: "Como escolher um parceiro comercial para ajudar nossa indústria?",
    heading: "Primeiro a necessidade. Depois, o parceiro.",
    intro: "O objetivo continua sendo industrializar o país. Para avaliar parceiros, precisamos entender quais insumos estão limitando a produção e o que o mercado oferece.",
    options: [
      { title: "Suprir insumos", text: "Investigar importações para os produtos de que a indústria precisa.", note: "Pode aliviar uma limitação imediata." },
      { title: "Fortalecer a oferta local", text: "Comparar a expansão doméstica com o custo de depender do exterior.", note: "Prioriza a capacidade produtiva interna." },
    ],
    conclusion: "Sem os preços e as condições das rotas, não há base para escolher um país. Abra a tela de mercado e reúna essas informações.",
    pin: "Comparar preços e condições das rotas antes de escolher um parceiro comercial.",
  },
  politics: {
    question: "Quero mudar o país, mas manter a estabilidade política. Como organizar as prioridades?",
    heading: "Uma mudança de cada vez, com o contexto à vista.",
    intro: "Crescimento econômico e estabilidade podem entrar em conflito. A ordem dos seus objetivos deve orientar a comparação, sem presumir que uma reforma seja sempre a melhor escolha.",
    options: [
      { title: "Preservar estabilidade", text: "Entender os apoios e resistências antes de propor uma mudança.", note: "Favorece a continuidade política." },
      { title: "Priorizar uma reforma", text: "Avaliar os custos de avançar no objetivo mesmo com oposição.", note: "Exige confirmar o conflito de prioridades." },
    ],
    conclusion: "Ainda faltam a composição do governo e os grupos de interesse. Uma captura pode esclarecer essas condições antes de escolhermos um caminho.",
    pin: "Revisar os grupos de interesse antes de priorizar uma reforma.",
  },
};
const activeId = ref(1);
const active = computed(() => sessions.value.find((session) => session.id === activeId.value)!);
const fixture = computed(() => active.value.fixture ? fixtures[active.value.fixture] : undefined);
const search = ref("");
const filteredSessions = computed(() => sessions.value.filter((session) => session.title.toLocaleLowerCase("pt-BR").includes(search.value.toLocaleLowerCase("pt-BR"))));
const overlayOpen = ref(true);
const leftOpen = ref(true);
const rightOpen = ref(true);
const narrow = ref(false);
const rightTab = ref<"summary" | "pins">("summary");
const pins = ref<string[]>(["Conferir saldo semanal e custo da construção antes de ampliar a fila."]);
const appearanceOpen = ref(false);
const opacity = ref(84);
const profile = ref("Comparativo");
const preview = ref<HTMLDialogElement>();
const previewTitle = ref("");
const composer = ref<HTMLTextAreaElement>();
const conversation = ref<HTMLElement>();
const launcher = ref<HTMLButtonElement>();
const notice = ref("");
const isFullscreen = ref(false);
let nextId = 10;
let noticeTimer: ReturnType<typeof setTimeout> | undefined;
let viewport: MediaQueryList;
let focusBeforePreview: HTMLElement | null = null;

function announce(message: string) {
  notice.value = message;
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => { notice.value = ""; }, 4200);
}
function syncViewport() {
  narrow.value = viewport.matches;
  leftOpen.value = !narrow.value;
  rightOpen.value = !narrow.value;
}
function toggleSidebar(side: "left" | "right") {
  if (side === "left") {
    leftOpen.value = !leftOpen.value;
    if (narrow.value) rightOpen.value = false;
  } else {
    rightOpen.value = !rightOpen.value;
    if (narrow.value) leftOpen.value = false;
  }
}
function selectSession(id: number) {
  activeId.value = id;
  if (narrow.value) leftOpen.value = false;
  nextTick(() => { conversation.value?.scrollTo({ top: conversation.value.scrollHeight }); composer.value?.focus(); });
}
function newSession() {
  const id = nextId++;
  sessions.value.unshift({ id, title: "Nova conversa", category: "Hoje", draft: "", attachments: [], messages: [] });
  search.value = "";
  selectSession(id);
}
function addAttachment() {
  if (active.value.attachments.length >= 4) return announce("Você pode reunir até quatro imagens nesta demonstração.");
  active.value.attachments.push({ id: nextId++, title: `Captura de exemplo ${active.value.attachments.length + 1}` });
  announce("Imagem ilustrativa anexada. Nenhuma tela foi capturada ou enviada.");
}
function showPreview(title: string) {
  focusBeforePreview = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  previewTitle.value = title;
  preview.value?.showModal();
}
function closePreview() {
  preview.value?.close();
  focusBeforePreview?.focus();
}
function sendMessage() {
  const session = active.value;
  if (!session.draft.trim() && !session.attachments.length) return;
  const text = session.draft.trim();
  session.messages.push({ id: nextId++, text, attachments: [...session.attachments] });
  if (!session.fixture && session.messages.length === 1) session.title = text.slice(0, 46) || "Conversa com imagem";
  session.draft = "";
  session.attachments = [];
  nextTick(() => { conversation.value?.scrollTo({ top: conversation.value.scrollHeight, behavior: "smooth" }); composer.value?.focus(); });
}
function togglePin(text: string) {
  if (pins.value.includes(text)) {
    pins.value = pins.value.filter((pin) => pin !== text);
    announce("Orientação desafixada.");
  } else {
    pins.value.push(text);
    announce("Orientação fixada. Feche o overlay para visualizar sobre o cenário.");
  }
}
async function toggleOverlay() {
  overlayOpen.value = !overlayOpen.value;
  appearanceOpen.value = false;
  if (narrow.value) { leftOpen.value = false; rightOpen.value = false; }
  await nextTick();
  if (overlayOpen.value) composer.value?.focus();
  else launcher.value?.focus();
}
async function toggleFullscreen() {
  try {
    if (document.fullscreenElement) await document.exitFullscreen();
    else await document.documentElement.requestFullscreen();
  } catch { announce("O navegador não permitiu expandir a prévia. Use a opção de tela cheia do navegador."); }
}
function syncFullscreen() { isFullscreen.value = Boolean(document.fullscreenElement); }
function handleKeys(event: KeyboardEvent) {
  if (preview.value?.open || event.isComposing) return;

  if (event.key === "Escape") {
    if (appearanceOpen.value) appearanceOpen.value = false;
    else if (narrow.value && (leftOpen.value || rightOpen.value)) { leftOpen.value = false; rightOpen.value = false; }
    else if (overlayOpen.value) { event.preventDefault(); void toggleOverlay(); }
  }
  if ((event.metaKey || event.ctrlKey) && event.shiftKey && event.code === "Space") {
    event.preventDefault(); void toggleOverlay();
  }
}
function composerKeys(event: KeyboardEvent) {
  if (event.key === "Enter" && !event.shiftKey && !event.isComposing) { event.preventDefault(); sendMessage(); }
}
onMounted(() => {
  viewport = window.matchMedia("(max-width: 1100px)");
  syncViewport();
  viewport.addEventListener("change", syncViewport);
  window.addEventListener("keydown", handleKeys);
  document.addEventListener("fullscreenchange", syncFullscreen);
  nextTick(() => { conversation.value?.scrollTo({ top: conversation.value.scrollHeight }); });
});
onUnmounted(() => {
  clearTimeout(noticeTimer);
  viewport.removeEventListener("change", syncViewport);
  window.removeEventListener("keydown", handleKeys);
  document.removeEventListener("fullscreenchange", syncFullscreen);
});
</script>

<template>
  <div class="prototype" :class="{ 'overlay-closed': !overlayOpen }" :style="{ '--panel-opacity': opacity / 100 }">
    <div class="world" aria-hidden="true"><img :src="atlasUrl" alt="" /><div class="world-shade"></div></div>

    <div v-if="!overlayOpen" class="scene">
      <header class="scene-header"><span class="scene-title">Um mundo de possibilidades.</span><span>Atlas ilustrativo · Brasil, 1836</span></header>
      <div class="scene-caption"><span>Prévia do overlay fechado</span><p>O jogo ocuparia esta área.<br />As orientações fixadas continuam à vista.</p></div>
      <aside v-if="pins.length" class="floating-pins" aria-label="Orientações fixadas sobre o cenário">
        <span class="floating-label"><img :src="markUrl" alt="" /> coplayer <Icon name="pin" :size="15" /></span>
        <p v-for="pin in pins" :key="pin">{{ pin }}</p>
        <small>Exemplo · sem acompanhamento em tempo real</small>
      </aside>
      <button ref="launcher" class="launch-button" @click="toggleOverlay"><img :src="markUrl" alt="" /><span>Abrir Coplayer</span><kbd>⌘ / Ctrl ⇧ Espaço</kbd></button>
      <span class="scene-disclaimer">Cenário desenhado para o protótipo. Nenhum jogo está conectado.</span>
    </div>

    <div v-else class="overlay">
      <a class="skip-link" href="#message-input">Ir para a mensagem</a>
      <header class="topbar">
        <div class="brand"><img :src="markUrl" alt="" /><span>coplayer<span class="brand-dot">.</span></span><span class="design-label">Estudo de interface</span></div>
        <div class="top-actions">
          <span class="game-label"><span class="status-dot"></span>Victoria 3 <span class="game-label-divider">/</span> Campanha de exemplo</span>
          <button class="icon-button" aria-label="Aparência do overlay" :aria-expanded="appearanceOpen" title="Aparência do overlay" @click="appearanceOpen = !appearanceOpen"><Icon name="settings" /></button>
          <button class="icon-button fullscreen-button" :aria-label="isFullscreen ? 'Sair da tela cheia da prévia' : 'Expandir prévia no navegador'" :title="isFullscreen ? 'Sair da tela cheia' : 'Expandir prévia'" @click="toggleFullscreen"><Icon name="expand" /></button>
          <button class="close-overlay" @click="toggleOverlay"><span>Voltar ao cenário</span><kbd>esc</kbd><Icon name="close" :size="17" /></button>
        </div>
        <section v-if="appearanceOpen" class="appearance-popover" aria-label="Aparência">
          <div class="section-heading"><h2>Aparência</h2><button class="icon-button small" aria-label="Fechar aparência" @click="appearanceOpen = false"><Icon name="close" :size="16" /></button></div>
          <label for="opacity">Opacidade do chat <output>{{ opacity }}%</output></label>
          <input id="opacity" v-model.number="opacity" type="range" min="60" max="98" />
          <p>Mais transparência para ver o cenário.<br />Mais opacidade para ler com conforto.</p>
        </section>
      </header>

      <div class="workspace" :class="{ 'left-hidden': !leftOpen, 'right-hidden': !rightOpen }">
        <button v-if="narrow && (leftOpen || rightOpen)" class="drawer-backdrop" aria-label="Fechar painel lateral" @click="leftOpen = false; rightOpen = false"></button>

        <aside v-if="leftOpen" id="sessions-panel" class="sessions-panel glass" aria-label="Sessões de chat">
          <div class="sidebar-top"><span class="subtle-label">Sua campanha</span><button class="icon-button small" aria-label="Recolher sessões" @click="toggleSidebar('left')"><Icon name="panels" :size="18" /></button></div>
          <div class="campaign-card"><span class="brazil-flag" aria-hidden="true"><i></i></span><div><strong>Um novo Brasil</strong><span>Victoria 3 · 1836</span></div></div>
          <button class="new-session" @click="newSession"><Icon name="plus" :size="18" />Nova conversa</button>
          <label class="search"><Icon name="search" :size="16" /><input v-model="search" type="search" placeholder="Buscar conversas" aria-label="Buscar conversas" /></label>
          <nav class="session-list" aria-label="Conversas da campanha">
            <template v-for="category in ['Hoje', 'Anteriormente']" :key="category">
              <template v-if="filteredSessions.some(session => session.category === category)">
                <h2>{{ category }}</h2>
                <button v-for="session in filteredSessions.filter(session => session.category === category)" :key="session.id" class="session-item" :class="{ selected: activeId === session.id }" :aria-current="activeId === session.id ? 'page' : undefined" @click="selectSession(session.id)"><Icon name="chat" :size="17" /><span>{{ session.title }}</span><span v-if="activeId === session.id" class="active-dot"></span></button>
              </template>
            </template>
            <p v-if="!filteredSessions.length" class="no-results">Nenhuma conversa encontrada.</p>
          </nav>
          <div class="sidebar-bottom"><div class="campaign-note"><Icon name="book" :size="18" /><p>Conversas diferentes.<br /><strong>A mesma campanha.</strong></p></div><span class="local-demo"><span class="status-dot"></span>Prévia local · dados de exemplo</span></div>
        </aside>

        <main class="chat-panel glass" :inert="narrow && (leftOpen || rightOpen)">
          <header class="chat-header">
            <div class="chat-title-group"><button class="icon-button" :aria-label="leftOpen ? 'Recolher sessões' : 'Mostrar sessões'" :aria-expanded="leftOpen" aria-controls="sessions-panel" @click="toggleSidebar('left')"><Icon name="panels" /></button><div><h1>{{ active.title }}</h1><span>Conversa da campanha · Um novo Brasil</span></div></div>
            <button class="icon-button" :aria-label="rightOpen ? 'Recolher informações da campanha' : 'Mostrar informações da campanha'" :aria-expanded="rightOpen" aria-controls="context-panel" @click="toggleSidebar('right')"><Icon name="context" /></button>
          </header>
          <section ref="conversation" class="conversation" aria-label="Mensagens">
            <div class="conversation-inner">
              <template v-if="fixture">
                <div class="conversation-date">Hoje <span>·</span> conversa demonstrativa</div>
                <article class="user-message"><span class="message-label">Você</span><p>{{ fixture.question }}</p><button v-if="active.fixture === 'economy'" class="message-attachment" @click="showPreview('Visão da campanha · imagem ilustrativa')"><img :src="atlasUrl" alt="Miniatura do atlas de demonstração" /><span>Visão da campanha<small>Imagem ilustrativa</small></span><Icon name="expand" :size="15" /></button></article>
                <article class="assistant-message">
                  <div class="assistant-signature"><img :src="markUrl" alt="" /><strong>Coplayer</strong><span>Resposta de exemplo</span></div>
                  <h2>{{ fixture.heading }}</h2><p>{{ fixture.intro }}</p>
                  <div class="comparison"><section v-for="(option, index) in fixture.options" :key="option.title"><span class="option-label">Caminho {{ index + 1 }}</span><h3>{{ option.title }}</h3><p>{{ option.text }}</p><span class="option-note"><Icon :name="index === 0 ? 'leaf' : 'target'" :size="15" />{{ option.note }}</span></section></div>
                  <div class="missing-context"><Icon name="help" :size="19" /><p>{{ fixture.conclusion }}</p></div>
                  <button class="pin-action" :class="{ pinned: pins.includes(fixture.pin) }" :aria-pressed="pins.includes(fixture.pin)" @click="togglePin(fixture.pin)"><Icon name="pin" :size="16" />{{ pins.includes(fixture.pin) ? 'Orientação fixada' : 'Fixar orientação sobre o jogo' }}<Icon v-if="pins.includes(fixture.pin)" name="check" :size="14" /></button>
                </article>
              </template>
              <div v-else-if="!active.messages.length" class="empty-conversation"><img :src="markUrl" alt="" /><span>Um novo olhar para a sua campanha</span><h2>O que vamos explorar?</h2><p>Abra uma conversa para cada dúvida.<br />Os objetivos da campanha seguem com você.</p><div class="starter-prompts"><button v-for="prompt in ['Como organizar minha economia?', 'Quais informações devo capturar?', 'Vamos rever minhas prioridades?']" :key="prompt" @click="active.draft = prompt; composer?.focus()">{{ prompt }}<Icon name="plus" :size="16" /></button></div></div>
              <template v-for="message in active.messages" :key="message.id">
                <article class="user-message added-message"><span class="message-label">Você</span><p v-if="message.text">{{ message.text }}</p><button v-for="attachment in message.attachments" :key="attachment.id" class="message-attachment" @click="showPreview(attachment.title)"><img :src="atlasUrl" alt="Atlas ilustrativo anexado" /><span>{{ attachment.title }}<small>Imagem ilustrativa</small></span></button></article>
                <article class="demo-receipt"><Icon name="check" :size="18" /><p>Mensagem adicionada à prévia.<span>Este protótipo demonstra a interface. Nenhuma mensagem ou imagem foi enviada a uma IA.</span></p></article>
              </template>
            </div>
          </section>
          <div class="composer-area">
            <div v-if="active.attachments.length" class="draft-attachments"><div v-for="attachment in active.attachments" :key="attachment.id" class="draft-attachment"><button @click="showPreview(attachment.title)"><img :src="atlasUrl" :alt="attachment.title" /><span>{{ attachment.title }}</span></button><button class="remove-attachment" :aria-label="`Remover ${attachment.title}`" @click="active.attachments = active.attachments.filter(item => item.id !== attachment.id)"><Icon name="close" :size="14" /></button></div></div>
            <form class="composer" @submit.prevent="sendMessage">
              <label class="sr-only" for="message-input">Mensagem para a conversa</label><textarea id="message-input" ref="composer" v-model="active.draft" rows="2" placeholder="Pergunte, compare caminhos ou conte o que mudou…" @keydown="composerKeys"></textarea>
              <div class="composer-toolbar"><button type="button" class="attach-button" :disabled="active.attachments.length >= 4" @click="addAttachment"><Icon name="image" :size="18" /><span>Anexar exemplo</span></button><div class="send-tools"><label class="profile-picker"><span class="sr-only">Perfil visual da resposta (demonstração)</span><select v-model="profile" @change="announce('Perfil selecionado para a prévia. Os textos de exemplo permanecem iguais.')"><option>Comparativo</option><option>Direto</option><option>Professor</option></select></label><button type="submit" class="send-button" aria-label="Adicionar mensagem à prévia" :disabled="!active.draft.trim() && !active.attachments.length"><Icon name="arrow" :size="21" /></button></div></div>
            </form><p class="composer-caption">Você decide o próximo passo. <span>Coplayer não executa ações no jogo.</span></p>
          </div>
        </main>

        <aside v-if="rightOpen" id="context-panel" class="context-panel glass" aria-label="Informações da campanha">
          <div class="context-header"><div><span class="subtle-label">Sempre à mão</span><h2>Sua campanha</h2></div><button class="icon-button small" aria-label="Recolher informações" @click="toggleSidebar('right')"><Icon name="context" :size="18" /></button></div>
          <div class="context-tabs" aria-label="Conteúdo da campanha"><button :aria-pressed="rightTab === 'summary'" @click="rightTab = 'summary'">Resumo</button><button :aria-pressed="rightTab === 'pins'" @click="rightTab = 'pins'">Fixadas <span>{{ pins.length }}</span></button></div>
          <div class="context-scroll">
            <template v-if="rightTab === 'summary'">
              <section class="campaign-overview"><span class="brazil-flag large" aria-hidden="true"><i></i></span><div><h3>Um novo Brasil</h3><span>Brasil · início em 1836</span></div><p>Uma campanha para construir<br />um país industrial.</p><span class="source-note">Contexto fictício deste protótipo</span></section>
              <section class="context-section"><div class="section-heading"><h3><Icon name="target" :size="17" />Seus objetivos</h3><span>Por prioridade</span></div><ol class="objectives"><li><span>Desenvolver a indústria</span><small>Objetivo principal</small></li><li><span>Preservar o orçamento</span></li><li><span>Manter estabilidade política</span></li></ol><span class="source-note">Exemplo de prioridades do jogador</span></section>
              <section class="context-section"><h3><Icon name="book" :size="17" />O que sabemos</h3><p>O foco da campanha é crescer com cautela. Ainda precisamos de informações do orçamento para comparar os próximos investimentos.</p><span class="source-note"><Icon name="clock" :size="13" />Resumo de exemplo · não é tempo real</span></section>
              <section class="pending-question"><span class="pending-dot"></span><div><h3>Uma informação pendente</h3><p>Qual é o saldo semanal com a fila atual de construção?</p></div></section>
            </template>
            <template v-else><div class="pins-intro"><Icon name="pin" :size="22" /><h3>Leve o essencial com você.</h3><p>Estas orientações permanecem visíveis na prévia quando o overlay está fechado.</p></div><article v-for="pin in pins" :key="pin" class="pinned-card"><p>{{ pin }}</p><button @click="togglePin(pin)"><Icon name="close" :size="14" />Desafixar</button></article><p v-if="!pins.length" class="no-results">Nenhuma orientação fixada. Use “Fixar orientação” em uma conversa de exemplo.</p><button v-if="pins.length" class="preview-pins" @click="toggleOverlay">Ver sobre o cenário<Icon name="expand" :size="16" /></button></template>
          </div>
          <div class="context-footer"><Icon name="book" :size="15" /><span>Compartilhado entre as sessões<br />desta campanha.</span></div>
        </aside>
      </div>
      <footer class="overlay-footer"><span>Protótipo visual <span class="footer-dot">·</span> Sem conexão com jogo ou IA</span><span class="footer-hint"><kbd>⌘ / Ctrl ⇧ Espaço</kbd> abrir / fechar</span></footer>
    </div>
    <Transition name="toast"><div v-if="notice" class="toast" role="status"><Icon name="check" :size="17" />{{ notice }}</div></Transition>
    <dialog ref="preview" class="image-dialog" @cancel.prevent="closePreview" @click="($event.target === preview) && closePreview()"><header><div><h2>{{ previewTitle }}</h2><p>Ilustração de demonstração · nenhuma tela foi capturada</p></div><button class="icon-button" aria-label="Fechar imagem" @click="closePreview"><Icon name="close" /></button></header><img :src="atlasUrl" alt="Atlas estilizado da América do Sul, criado para o protótipo" /></dialog>
  </div>
</template>
