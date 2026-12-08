<script setup lang="ts">
// Logo do provedor de e-mail de uma caixa (Gmail, Hostinger, Outlook…). Sem identificação, mostra o envelope.
import { computed } from 'vue';
import { provedorDaConta } from '@/lib/provedores';
import type { MailAccountDto } from '@/types/mail';

const props = withDefaults(defineProps<{ conta: Pick<MailAccountDto, 'provider' | 'imapHost' | 'email'>; tamanho?: number }>(), { tamanho: 20 });
const provedor = computed(() => provedorDaConta(props.conta));
</script>

<template>
  <img :src="provedor.logo" :alt="provedor.nome" :title="provedor.nome" :width="tamanho" :height="tamanho" class="shrink-0 rounded-[22%]" loading="lazy" />
</template>
