<script setup lang="ts">
import { ComputerDesktopIcon, DevicePhoneMobileIcon } from '@heroicons/vue/24/outline';
import { useInstalarPwa } from '@/composables/useInstalarPwa';
import { DOWNLOAD_MAC, DOWNLOAD_WINDOWS, dentroDoAppDesktop, sistemaDoUsuario } from '@/lib/appDesktop';

// Instalar o app: o PWA (um clique no Chrome/Edge/Android; passo a passo no iOS)
// e o app de janela própria para Mac e Windows. Dentro do app de janela própria
// ou do PWA já instalado não há o que oferecer.
const { modo, passos, rotulo, instalando, instalado, instalar } = useInstalarPwa();
const sistema = sistemaDoUsuario();
const noApp = dentroDoAppDesktop();
const desktop = [
  { id: 'mac', nome: 'Mac', arquivo: '.dmg', href: DOWNLOAD_MAC },
  { id: 'windows', nome: 'Windows', arquivo: '.exe', href: DOWNLOAD_WINDOWS },
] as const;
</script>

<template>
  <section v-if="!noApp" class="mb-6">
    <h3 class="text-[11px] font-bold text-[var(--muted)] uppercase tracking-wider mb-2 flex items-center gap-1">
      <ComputerDesktopIcon class="w-4 h-4" /> Instalar o app
    </h3>
    <div class="bg-[var(--bg)] rounded-xl divide-y divide-[var(--border)]">
      <div class="flex items-center justify-between gap-3 px-4 py-3">
        <div class="min-w-0">
          <p class="text-[14px] text-[var(--text)] font-medium flex items-center gap-1.5">
            <DevicePhoneMobileIcon class="w-4 h-4 shrink-0" /> Aplicativo (PWA)
          </p>
          <p class="text-[12px] text-[var(--muted)]">
            <template v-if="instalado">Já instalado neste aparelho.</template>
            <template v-else-if="modo === 'prompt'">Android, Chrome e Edge: ícone na tela e janela própria.</template>
            <template v-else-if="modo === 'ios'">No {{ rotulo }}: {{ passos.join(' → ') }}.</template>
            <template v-else>Abra no Chrome ou no Edge para instalar como app.</template>
          </p>
        </div>
        <button
          v-if="modo === 'prompt' && !instalado"
          type="button"
          class="shrink-0 px-3 py-1.5 rounded-lg bg-[var(--accent)] text-white text-[13px] font-semibold disabled:opacity-60"
          :disabled="instalando"
          @click="instalar"
        >
          {{ instalando ? 'Instalando…' : 'Instalar' }}
        </button>
      </div>

      <div v-for="d in desktop" :key="d.id" class="flex items-center justify-between gap-3 px-4 py-3">
        <div class="min-w-0">
          <p class="text-[14px] text-[var(--text)] font-medium">
            {{ d.nome }}
            <span v-if="sistema === d.id" class="ml-1 text-[10px] uppercase tracking-wide text-[var(--accent)]">seu sistema</span>
          </p>
          <p class="text-[12px] text-[var(--muted)]">App de janela própria ({{ d.arquivo }})</p>
        </div>
        <a
          :href="d.href"
          class="shrink-0 px-3 py-1.5 rounded-lg text-[13px] font-semibold"
          :class="sistema === d.id ? 'bg-[var(--accent)] text-white' : 'border border-[var(--border)] text-[var(--text)]'"
        >
          Baixar
        </a>
      </div>
    </div>
  </section>
</template>
