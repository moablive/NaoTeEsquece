-- Camada Dinheiro no feed .ics: desligada por padrão.
--
-- O feed `/api/feed/<token>.ics` é público por design (o token é o segredo) e nasceu só com
-- tarefas. Exportar lançamento financeiro (valor, categoria, conta) para Google/Apple sem o dono
-- pedir seria entregar o extrato dele a terceiros — então o financeiro no feed é **opt-in**.
alter table user_prefs
  add column if not exists ics_export_money boolean not null default false;

comment on column user_prefs.ics_export_money is
  'Exportar lançamentos do módulo Dinheiro no feed .ics público por token (padrão: não).';
