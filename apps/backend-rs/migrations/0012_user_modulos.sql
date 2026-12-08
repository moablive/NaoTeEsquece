-- Módulos que cada conta contratou (tarefas = tarefas + agenda + kanban, notas, email, dinheiro).
-- Quem já usava o app antes desta tabela fica com tudo, sem prazo.
create table if not exists user_modulos (
  loginhub_id integer primary key,
  modulos text[] not null default '{}',
  ativo boolean not null default true,
  ate timestamptz,
  origem varchar(20) not null default 'manual',
  updated_at timestamptz not null default now()
);

insert into user_modulos (loginhub_id, modulos, origem)
select loginhub_id, array['tarefas','notas','email','dinheiro'], 'legado' from user_settings
on conflict (loginhub_id) do nothing;
