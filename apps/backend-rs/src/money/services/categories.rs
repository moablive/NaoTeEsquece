//! Porta de `packages/services/src/categories.ts`.
use sqlx::PgPool;

const DEFAULT_CATEGORIES: [(&str, &str); 29] = [
    ("Controle 📊", "expense"),
    ("Alimentação 🍔|/🍽️", "expense"),
    ("Assinaturas 📺", "expense"),
    ("Barbearia & Estética 💈", "expense"),
    ("CARRO 🛻", "expense"),
    ("Casa 🏠", "expense"),
    ("Comunicação 📶", "expense"),
    ("Empréstimos 🧾", "expense"),
    ("Estacionamento 🅿️", "expense"),
    ("Estudos 📚", "expense"),
    ("Farmácia 💊", "expense"),
    ("FATURAS 💳", "expense"),
    ("Impostos 📄", "expense"),
    ("Investimentos 📈", "expense"),
    ("Lazer 🍻", "expense"),
    ("Locações 📦", "expense"),
    ("Mercado 🛒", "expense"),
    ("Salário 💵", "income"),
    ("Saúde 🩺", "expense"),
    ("TI 🤖", "expense"),
    ("Transporte 🚕", "expense"),
    ("Vestuário 👕", "expense"),
    ("Viagens 🎒", "expense"),
    ("Honorários 💼", "income"),
    ("Combustível ⛽", "expense"),
    ("Contabilidade 🧮", "expense"),
    ("Advogado ⚖️", "expense"),
    ("Pensão 💸", "expense"),
    ("Lavagem 🧽", "expense"),
];

const PRESET_COLORS: [&str; 8] = [
    "#ef4444", "#f97316", "#eab308", "#22c55e", "#06b6d4", "#3b82f6", "#8b5cf6", "#ec4899",
];

/// Semeia as categorias padrão do usuário. Idempotente.
pub async fn ensure_default_categories(db: &PgPool, loginhub_id: i32) -> anyhow::Result<()> {
    for (i, (name, kind)) in DEFAULT_CATEGORIES.iter().enumerate() {
        sqlx::query(
            "insert into money_categories (loginhub_id, name, type, color) values ($1, $2, $3::money_category_type, $4)
             on conflict (loginhub_id, name, type) do nothing",
        )
        .bind(loginhub_id)
        .bind(name)
        .bind(kind)
        .bind(PRESET_COLORS[i % PRESET_COLORS.len()])
        .execute(db)
        .await?;
    }
    Ok(())
}

/// Categoria em que caem os lançamentos propostos por e-mail. Criada sob demanda (uma por tipo)
/// para não precisar adivinhar a categoria certa — o dono reclassifica no app quando quiser.
pub const CATEGORIA_EMAIL: &str = "E-mail 📧";

/// Categoria de fatura de cartão. O financeiro reconhece "pagamento de fatura" pelo par
/// *conta de cartão de crédito* + *categoria com FATURA no nome* (`ledger::is_fatura_payment_tx`),
/// então a fatura que chega por e-mail precisa cair aqui para a dívida do cartão cair quando
/// for paga — em "E-mail 📧" ela viraria uma COMPRA no cartão e aumentaria a dívida.
pub const CATEGORIA_FATURA: &str = "FATURAS 💳";

/// Categoria de fatura do dono: usa a que ele já tem (qualquer uma com FATURA no nome,
/// que é o que o financeiro enxerga) e, se não houver nenhuma, cria a padrão.
pub async fn garantir_categoria_fatura(
    ex: &mut sqlx::PgConnection,
    loginhub_id: i32,
) -> sqlx::Result<uuid::Uuid> {
    let existente: Option<(uuid::Uuid,)> = sqlx::query_as(
        "select id from money_categories
          where loginhub_id = $1 and type = 'expense' and upper(name) like '%FATURA%'
          order by created_at, id limit 1",
    )
    .bind(loginhub_id)
    .fetch_optional(&mut *ex)
    .await?;
    if let Some((id,)) = existente {
        return Ok(id);
    }
    let (id,): (uuid::Uuid,) = sqlx::query_as(
        "insert into money_categories (loginhub_id, name, type, color) values ($1, $2, 'expense', $3)
         on conflict (loginhub_id, name, type) do update set name = excluded.name returning id",
    )
    .bind(loginhub_id)
    .bind(CATEGORIA_FATURA)
    .bind("#ef4444")
    .fetch_one(ex)
    .await?;
    Ok(id)
}

/// Devolve o id da categoria `CATEGORIA_EMAIL` do tipo pedido, criando-a se faltar. Idempotente.
pub async fn garantir_categoria_email<'e, E>(ex: E, loginhub_id: i32, tipo: &str) -> sqlx::Result<uuid::Uuid>
where
    E: sqlx::PgExecutor<'e>,
{
    // Um `insert ... on conflict do update ... returning` resolve criação e leitura numa ida só.
    let (id,): (uuid::Uuid,) = sqlx::query_as(
        "insert into money_categories (loginhub_id, name, type, color) values ($1, $2, $3::money_category_type, $4)
         on conflict (loginhub_id, name, type) do update set name = excluded.name returning id",
    )
    .bind(loginhub_id)
    .bind(CATEGORIA_EMAIL)
    .bind(tipo)
    .bind("#06b6d4")
    .fetch_one(ex)
    .await?;
    Ok(id)
}
