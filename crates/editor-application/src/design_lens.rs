//! Design Lens y composición de kits (TASK-232, composable-studio
//! C26): GDD enlazado, lentes de diseño como vistas derivadas y
//! descubrimiento paginado sobre el registro de kits C09.
//!
//! ## Relación con las lenses R1 (TASK-181)
//!
//! `editor_protocol::lenses` ya implementa siete lentes de
//! proyección sobre `SceneDocument` (gameplay, animation, level,
//! visual, debug, testing, delivery) servidas como
//! `lens.list`/`lens.query` en MCP. Esas lentes se reutilizan tal
//! cual: este módulo no las duplica ni las toca. Las lentes C26
//! (diseño, rig, motion, assets, bioma) son otra preocupación —
//! vistas de **composición entre registros** (GDD, kits instalados,
//! Lab C23, rig C12/C13, mundo C19) — y viven aquí como datos
//! serializables ([`DesignLensDef`]) evaluados sobre contextos
//! prestados, nunca como copias cacheadas de esos registros.
//!
//! ## GDD enlazado (sin base de conocimiento paralela)
//!
//! El GDD es un documento Markdown del proyecto (texto en el
//! `ProjectStore` bajo [`GDD_STORE_PATH`], referenciado desde
//! `SceneDocument::extension_data` con [`GDD_SCENE_EXTENSION_KEY`]
//! siguiendo el patrón de `rig_studio`/`world_studio`). El parser
//! cubre un subconjunto **declarado**: encabezados ATX
//! (`#`..`######`), ítems de lista (`-`, `*`, `1.`), párrafos y
//! líneas en blanco. Todo lo demás ( fences, tablas, blockquotes)
//! se conserva verbatim como párrafo sin interpretar. Los enlaces
//! `[texto](ref)` se extraen de encabezados, párrafos y listas;
//! `ref` es tipada por esquema: `asset:`, `rule:`, `kit:`,
//! `scene:`, `locale:`. Objetivos con `://`, anclas `#…` o sin
//! esquema son `External` (no se resuelven); un esquema desconocido
//! es un diagnóstico tipado.
//!
//! El índice de referencias ([`GddIndex`]) es **derivado**: se
//! reconstruye siempre desde el GDD + el [`RefUniverse`] (kits
//! instalados, Lab, localización, escenas) y nunca se persiste
//! como autoridad. Borrarlo y reconstruirlo produce exactamente el
//! mismo resultado (test). Las referencias resuelven contra
//! registros existentes: nada aquí es una segunda fuente de verdad.
//!
//! ## Lentes como datos, paginación por cursor
//!
//! Una lente es una definición serializable {fuentes, esquemas,
//! `name_contains`} evaluada sobre un [`DesignLensContext`]
//! prestado: devuelve [`DesignRef`]s ordenados por objetivo
//! (`asset:…`, `rule:…`, `bone:…`, `clip:…`, `biome:…`, `kit:…`)
//! sin copiar los datos de origen. Declarar una lente nueva es
//! aportar datos (p. ej. JSON vía [`parse_lens_def`]), sin código
//! nuevo del core (test). El descubrimiento (refs, kits) pagina
//! con cursor opaco = último objetivo entregado, orden
//! determinista por clave ascendente; las páginas particionan el
//! conjunto sin solape ni huecos.
//!
//! ## Composición de kits
//!
//! Los packs instalables siguen siendo los kits del registro C09
//! ([`crate::extension::kit`]) y los generadores de
//! [`crate::extension::generator`]: este módulo no crea otro
//! catálogo. [`install_kit_checked`] añade, antes de instalar, la
//! detección de conflictos entre kits (misma ruta lógica de
//! asset, misma función DSL en dos kits, o misma receta
//! *publicada* por dos kits): un conflicto es un diagnóstico
//! tipado ([`ComposeError::Conflicts`]) y no instala nada —
//! nunca corrupción silenciosa. Consumir una receta builtin
//! (`builtin.logic-recipes`, TASK-597) no es publicarla: dos
//! kits que reutilizan el mismo nombre builtin resuelven la
//! misma definición única y componen sin conflicto. El
//! registro C09 existente no se modifica.
//!
//! ## Superficies y NOT_RUN explícitos
//!
//! Entregado: API SDK (este módulo), CLI `design-index` /
//! `design-lens` en `editor-scene-cli` siguiendo el patrón de
//! sesiones de kits, y el contrato de backend (índice navegable +
//! paginación) como mínimo. **NOT_RUN** en esta tarea: panel GUI
//! de selector de lentes (sin fichero React nuevo; los patrones
//! C12/C14/C16 no se tocaron), herramientas MCP/WebMCP/Code Mode
//! para lentes de diseño (las R1 `lens.*` siguen siendo la
//! superficie MCP de lentes), y DSL de autoría para lentes (las
//! definiciones son datos JSON consumibles por SDK/CLI).
//!
//! Sin dependencias nuevas: el parser del subconjunto es propio
//! (Markdown completo sería desproporcionado para el subconjunto
//! declarado; licencia: código propio del proyecto, MIT/Apache-2.0).

use std::collections::{BTreeMap, BTreeSet};

use editor_model::SceneDocument;
use editor_model::animation_clip::AnimationClip;
use editor_model::gameplay_lab::{LabBehaviorSpec, LabScenario};
use editor_model::localization::LocalizationCatalog;
use editor_model::ports::ExtensionRegistryPort;
use editor_model::ports::StoreError;
use editor_model::rig_studio::RigStudioState;
use editor_model::world_studio::{GeneratedWorld, biome_identifier};
use serde::{Deserialize, Serialize};

use crate::extension::kit::{
    KitError, KitManifest, KitSummary, install_kit, parse_kit_manifest, read_installed_kits,
};
use crate::ports::project_store::ProjectStore;

/// Ruta en el ProjectStore donde vive el texto del GDD.
pub const GDD_STORE_PATH: &str = "docs/gdd.md";
/// Clave en `SceneDocument::extension_data` que referencia el GDD.
pub const GDD_SCENE_EXTENSION_KEY: &str = "gdd_path";
/// Tamaño de página por defecto para listados paginados.
pub const DEFAULT_PAGE_SIZE: usize = 20;
/// Tamaño de página máximo aceptado.
pub const MAX_PAGE_SIZE: usize = 100;

// ─────────────────────────────────────────────────────────────────────────────
// Errores
// ─────────────────────────────────────────────────────────────────────────────

/// Errores de las superficies C26 (GDD, lentes, paginación, composición).
#[derive(Debug, thiserror::Error)]
pub enum DesignLensError {
    /// `page_size` fuera de `1..=MAX_PAGE_SIZE`.
    #[error("invalid page_size {0}: expected 1..={MAX_PAGE_SIZE}")]
    InvalidPageSize(usize),
    /// Definición de lente inválida (JSON o validación).
    #[error("invalid design lens: {0}")]
    InvalidLens(String),
    /// El GDD no existe en el store.
    #[error("gdd not found at {0}: no linked design document in this project")]
    GddNotFound(String),
    /// Fallo del ProjectStore subyacente.
    #[error("design store error: {0}")]
    Store(StoreError),
}

impl From<StoreError> for DesignLensError {
    fn from(error: StoreError) -> Self {
        DesignLensError::Store(error)
    }
}

/// Error de composición de kits: conflicto tipado o error del registro C09.
#[derive(Debug, thiserror::Error)]
pub enum ComposeError {
    /// Conflicto entre kits detectado antes de instalar nada.
    #[error("kit composition conflict: {0:?}")]
    Conflicts(Vec<KitConflict>),
    /// Error del registro de kits (duplicado, incompatible, …).
    #[error("kit install failed: {0}")]
    Kit(#[from] KitError),
}

// ─────────────────────────────────────────────────────────────────────────────
// GDD: parser del subconjunto Markdown declarado
// ─────────────────────────────────────────────────────────────────────────────

/// Esquema tipado de una referencia del GDD.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefScheme {
    /// `asset:<ruta-lógica>` — asset de un kit o del proyecto.
    Asset,
    /// `rule:<nombre>` — regla del Lab C23 o receta de un kit.
    Rule,
    /// `kit:<id>` — kit o generador instalado (registro C09).
    Kit,
    /// `scene:<id>` — escena del proyecto.
    Scene,
    /// `locale:<tag>` — locale de la localización C21.
    Locale,
    /// Objetivo externo o relativo: no se resuelve contra registros.
    External,
    /// Esquema desconocido `foo:…` (diagnóstico tipado, no resuelve).
    Unknown(String),
}

impl RefScheme {
    /// Nombre wire del esquema (`"asset"`, `"external"`, …).
    pub fn as_str(&self) -> String {
        match self {
            RefScheme::Asset => "asset".to_string(),
            RefScheme::Rule => "rule".to_string(),
            RefScheme::Kit => "kit".to_string(),
            RefScheme::Scene => "scene".to_string(),
            RefScheme::Locale => "locale".to_string(),
            RefScheme::External => "external".to_string(),
            RefScheme::Unknown(scheme) => scheme.clone(),
        }
    }

    /// Clasifica un objetivo crudo `[texto](objetivo)`.
    pub fn classify(target: &str) -> (RefScheme, String) {
        if target.contains("://") || target.starts_with('#') {
            return (RefScheme::External, target.to_string());
        }
        match target.split_once(':') {
            Some(("asset", value)) => (RefScheme::Asset, value.to_string()),
            Some(("rule", value)) => (RefScheme::Rule, value.to_string()),
            Some(("kit", value)) => (RefScheme::Kit, value.to_string()),
            Some(("scene", value)) => (RefScheme::Scene, value.to_string()),
            Some(("locale", value)) => (RefScheme::Locale, value.to_string()),
            Some((scheme, value)) if !scheme.is_empty() && !scheme.contains('/') => {
                (RefScheme::Unknown(scheme.to_string()), value.to_string())
            }
            _ => (RefScheme::External, target.to_string()),
        }
    }
}

/// Un bloque del subconjunto declarado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GddBlock {
    /// Encabezado ATX (`#`..`######` + espacio + texto).
    Heading {
        /// Nivel (1..=6).
        level: u8,
        /// Texto del encabezado (sin los `#` ni espacios extremos).
        text: String,
        /// Línea 1-based en el documento original.
        line: usize,
    },
    /// Línea de párrafo (verbatim, incluye lo fuera del subconjunto).
    Paragraph {
        /// Texto verbatim de la línea.
        text: String,
        /// Línea 1-based.
        line: usize,
    },
    /// Ítem de lista (`-`, `*` o `N.`).
    ListItem {
        /// Sangría (espacios iniciales) verbatim, como conteo.
        indent: usize,
        /// Marcador verbatim (`"-"`, `"*"`, `"3."`).
        marker: String,
        /// Texto del ítem tras el marcador.
        text: String,
        /// Línea 1-based.
        line: usize,
    },
    /// Línea en blanco (normalizada a `""` al serializar).
    Blank,
}

impl GddBlock {
    /// Texto donde buscar enlaces, si el bloque porta prosa.
    fn prose_text(&self) -> Option<&str> {
        match self {
            GddBlock::Heading { text, .. } => Some(text),
            GddBlock::Paragraph { text, .. } => Some(text),
            GddBlock::ListItem { text, .. } => Some(text),
            GddBlock::Blank => None,
        }
    }

    /// Línea 1-based del bloque (0 para blancos sin posición propia).
    fn line_number(&self) -> usize {
        match self {
            GddBlock::Heading { line, .. } => *line,
            GddBlock::Paragraph { line, .. } => *line,
            GddBlock::ListItem { line, .. } => *line,
            GddBlock::Blank => 0,
        }
    }
}

/// Un enlace extraído del GDD con su sección y línea.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GddLink {
    /// Texto visible del enlace.
    pub text: String,
    /// Objetivo crudo entre paréntesis.
    pub target: String,
    /// Esquema clasificado.
    pub scheme: RefScheme,
    /// Valor tras el esquema (u objetivo completo si es externo).
    pub value: String,
    /// Línea 1-based donde aparece.
    pub line: usize,
    /// Ruta de sección: encabezados ancestros unidos con `" > "`.
    pub section: String,
}

/// Documento GDD parseado al subconjunto declarado.
///
/// El parseo es infalible por diseño: lo que no encaja en el
/// subconjunto se conserva verbatim como párrafo, y un enlace mal
/// formado (sin cerrar) es simplemente texto. La serialización es
/// la inversa sobre entradas canónicas del subconjunto:
/// `serialize(parse(x)) == x` para texto terminado en `\n` cuyas
/// líneas en blanco son `""` (test de roundtrip).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GddDocument {
    /// Bloques en orden de documento.
    pub blocks: Vec<GddBlock>,
}

fn parse_list_item(line: &str) -> Option<GddBlock> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[indent..];
    for marker in ["- ", "* "] {
        if let Some(text) = rest.strip_prefix(marker) {
            return Some(GddBlock::ListItem {
                indent,
                marker: marker.trim_end().to_string(),
                text: text.to_string(),
                line: 0,
            });
        }
    }
    let digits: usize = rest.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 {
        if let Some(text) = rest[digits..].strip_prefix(". ") {
            return Some(GddBlock::ListItem {
                indent,
                marker: rest[..=digits].to_string(),
                text: text.to_string(),
                line: 0,
            });
        }
    }
    None
}

impl GddDocument {
    /// Parsea texto Markdown al subconjunto declarado.
    pub fn parse(text: &str) -> GddDocument {
        let mut blocks = Vec::new();
        for (index, raw_line) in text.lines().enumerate() {
            let line_number = index + 1;
            let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
            if line.trim().is_empty() {
                blocks.push(GddBlock::Blank);
                continue;
            }
            let hashes = line.chars().take_while(|c| *c == '#').count();
            if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
                blocks.push(GddBlock::Heading {
                    level: hashes as u8,
                    text: line[hashes..].trim().to_string(),
                    line: line_number,
                });
                continue;
            }
            if let Some(mut item) = parse_list_item(line) {
                match &mut item {
                    GddBlock::ListItem { line: slot, .. } => *slot = line_number,
                    _ => unreachable!(),
                }
                blocks.push(item);
                continue;
            }
            blocks.push(GddBlock::Paragraph {
                text: line.to_string(),
                line: line_number,
            });
        }
        GddDocument { blocks }
    }

    /// Serializa al subconjunto declarado (una línea por bloque,
    /// terminada en `\n` cuando hay bloques).
    pub fn serialize(&self) -> String {
        let mut out = String::new();
        for block in &self.blocks {
            match block {
                GddBlock::Heading { level, text, .. } => {
                    out.push_str(&"#".repeat(*level as usize));
                    out.push(' ');
                    out.push_str(text);
                }
                GddBlock::Paragraph { text, .. } => out.push_str(text),
                GddBlock::ListItem {
                    indent,
                    marker,
                    text,
                    ..
                } => {
                    out.push_str(&" ".repeat(*indent));
                    out.push_str(marker);
                    out.push(' ');
                    out.push_str(text);
                }
                GddBlock::Blank => {}
            }
            out.push('\n');
        }
        out
    }

    /// Enlaces extraídos en orden de documento (derivado, nunca
    /// almacenado como autoridad).
    pub fn links(&self) -> Vec<GddLink> {
        let mut links = Vec::new();
        let mut section_stack: Vec<(u8, String)> = Vec::new();
        for block in &self.blocks {
            if let GddBlock::Heading { level, text, .. } = block {
                while section_stack.last().is_some_and(|(lvl, _)| *lvl >= *level) {
                    section_stack.pop();
                }
                section_stack.push((*level, text.clone()));
            }
            let Some(prose) = block.prose_text() else {
                continue;
            };
            let section = section_stack
                .iter()
                .map(|(_, text)| text.as_str())
                .collect::<Vec<_>>()
                .join(" > ");
            for (text, target) in extract_links(prose) {
                let (scheme, value) = RefScheme::classify(&target);
                links.push(GddLink {
                    text,
                    target,
                    scheme,
                    value,
                    line: block.line_number(),
                    section: section.clone(),
                });
            }
        }
        links
    }
}

/// Extrae pares `[texto](objetivo)` sin anidamiento del subconjunto.
fn extract_links(prose: &str) -> Vec<(String, String)> {
    let bytes = prose.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(close) = prose[i + 1..].find("](") {
                let text_start = i + 1;
                let text_end = text_start + close;
                let target_start = text_end + 2;
                if let Some(paren) = prose[target_start..].find(')') {
                    let target_end = target_start + paren;
                    let target = &prose[target_start..target_end];
                    if !target.chars().any(char::is_whitespace) {
                        out.push((prose[text_start..text_end].to_string(), target.to_string()));
                        i = target_end + 1;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    out
}

// ─────────────────────────────────────────────────────────────────────────────
// Universo de resolución e índice derivado
// ─────────────────────────────────────────────────────────────────────────────

/// Veredicto de resolución de una referencia tipada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefVerdict {
    /// El destino existe en el universo de registros.
    Resolved,
    /// Referencia tipada cuyo destino no existe (colgante).
    Dangling,
    /// Esquema desconocido: no es uno de los declarados.
    UnknownScheme,
    /// Enlace externo/relativo: fuera del espacio de nombres.
    External,
}

/// Conjuntos de ids existentes contra los que resuelven las
/// referencias. Se construye desde registros reales (kits
/// instalados, Lab, localización); nunca se persiste como
/// autoridad — es una foto derivada para resolver un índice.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefUniverse {
    /// Rutas lógicas de assets (`characters/player`, …).
    pub assets: BTreeSet<String>,
    /// Nombres de reglas: entidades del Lab y recetas de kits.
    pub rules: BTreeSet<String>,
    /// Ids de kits y generadores instalados.
    pub kits: BTreeSet<String>,
    /// Ids de escenas conocidas.
    pub scenes: BTreeSet<String>,
    /// Tags de locale en uso (incluido el locale por defecto).
    pub locales: BTreeSet<String>,
}

impl RefUniverse {
    /// Universo vacío.
    pub fn new() -> Self {
        Self::default()
    }

    /// Añade los assets, recetas e ids de unos kits (instalados).
    pub fn with_kits(mut self, kits: &[KitManifest]) -> Self {
        for kit in kits {
            self.kits.insert(kit.id.clone());
            for asset in &kit.content.assets {
                self.assets.insert(asset.logical_path.clone());
            }
            for recipe in &kit.content.recipes {
                self.rules.insert(recipe.clone());
            }
        }
        self
    }

    /// Añade los ids de generadores instalados al espacio `kit:`.
    pub fn with_generators(mut self, generator_ids: &[String]) -> Self {
        for id in generator_ids {
            self.kits.insert(id.clone());
        }
        self
    }

    /// Añade las entidades del Lab al espacio `rule:`.
    pub fn with_lab(mut self, lab: &LabScenario) -> Self {
        for behavior in &lab.behaviors {
            self.rules.insert(behavior.entity().to_string());
        }
        self
    }

    /// Añade escenas y assets extra conocidos por el llamante.
    pub fn with_scenes(mut self, scenes: &[String]) -> Self {
        for scene in scenes {
            self.scenes.insert(scene.clone());
        }
        self
    }

    /// Añade rutas lógicas de asset extra.
    pub fn with_assets(mut self, assets: &[String]) -> Self {
        for asset in assets {
            self.assets.insert(asset.clone());
        }
        self
    }

    /// Añade los locales en uso del catálogo C21.
    pub fn with_locales(mut self, catalog: &LocalizationCatalog) -> Self {
        self.locales.insert(catalog.default_locale.to_string());
        for locale in catalog.locales_in_use() {
            self.locales.insert(locale.to_string());
        }
        self
    }

    /// ¿Existe `value` en el espacio `scheme`?
    pub fn contains(&self, scheme: &RefScheme, value: &str) -> bool {
        match scheme {
            RefScheme::Asset => self.assets.contains(value),
            RefScheme::Rule => self.rules.contains(value),
            RefScheme::Kit => self.kits.contains(value),
            RefScheme::Scene => self.scenes.contains(value),
            RefScheme::Locale => self.locales.contains(value),
            RefScheme::External | RefScheme::Unknown(_) => false,
        }
    }

    /// Veredicto para un enlace dado.
    pub fn resolve(&self, link: &GddLink) -> RefVerdict {
        match &link.scheme {
            RefScheme::External => RefVerdict::External,
            RefScheme::Unknown(_) => RefVerdict::UnknownScheme,
            scheme if self.contains(scheme, &link.value) => RefVerdict::Resolved,
            _ => RefVerdict::Dangling,
        }
    }
}

/// Una entrada del índice derivado: una cita concreta del GDD.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GddRefEntry {
    /// Objetivo crudo (`asset:characters/player`).
    pub target: String,
    /// Esquema clasificado.
    pub scheme: RefScheme,
    /// Valor tras el esquema.
    pub value: String,
    /// Texto visible del enlace.
    pub link_text: String,
    /// Ruta de sección donde aparece.
    pub section: String,
    /// Línea 1-based.
    pub line: usize,
    /// Resultado de resolución contra el universo.
    pub verdict: RefVerdict,
}

/// Diagnóstico accionable para una referencia colgante o con
/// esquema desconocido: siempre con sección y línea.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GddDiagnostic {
    /// Objetivo crudo.
    pub target: String,
    /// Esquema clasificado.
    pub scheme: RefScheme,
    /// Valor tras el esquema.
    pub value: String,
    /// Ruta de sección.
    pub section: String,
    /// Línea 1-based.
    pub line: usize,
    /// Mensaje legible (incluye sección y línea).
    pub message: String,
}

/// Índice navegable derivado del GDD + universo. Se reconstruye
/// siempre; no es una segunda fuente de verdad.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GddIndex {
    /// Entradas ordenadas por (objetivo, sección, línea).
    pub entries: Vec<GddRefEntry>,
}

impl GddIndex {
    /// Construye el índice desde el documento y el universo.
    pub fn build(doc: &GddDocument, universe: &RefUniverse) -> GddIndex {
        let mut entries: Vec<GddRefEntry> = doc
            .links()
            .iter()
            .map(|link| {
                let verdict = universe.resolve(link);
                GddRefEntry {
                    target: link.target.clone(),
                    scheme: link.scheme.clone(),
                    value: link.value.clone(),
                    link_text: link.text.clone(),
                    section: link.section.clone(),
                    line: link.line,
                    verdict,
                }
            })
            .collect();
        entries
            .sort_by(|a, b| (&a.target, &a.section, a.line).cmp(&(&b.target, &b.section, b.line)));
        GddIndex { entries }
    }

    /// Navegación inversa: citas de un destino dado.
    pub fn citations_of(&self, scheme: &RefScheme, value: &str) -> Vec<&GddRefEntry> {
        self.entries
            .iter()
            .filter(|entry| &entry.scheme == scheme && entry.value == value)
            .collect()
    }

    /// Navegación inversa por objetivo crudo completo.
    pub fn citations_of_target(&self, target: &str) -> Vec<&GddRefEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.target == target)
            .collect()
    }

    /// Diagnósticos: referencias colgantes y esquemas desconocidos,
    /// en el orden del índice.
    pub fn diagnostics(&self) -> Vec<GddDiagnostic> {
        self.entries
            .iter()
            .filter(|entry| {
                matches!(
                    entry.verdict,
                    RefVerdict::Dangling | RefVerdict::UnknownScheme
                )
            })
            .map(|entry| {
                let reason = match entry.verdict {
                    RefVerdict::Dangling => "dangling reference: target not found",
                    RefVerdict::UnknownScheme => "unknown ref scheme",
                    _ => unreachable!(),
                };
                GddDiagnostic {
                    target: entry.target.clone(),
                    scheme: entry.scheme.clone(),
                    value: entry.value.clone(),
                    section: entry.section.clone(),
                    line: entry.line,
                    message: format!(
                        "{reason} '{}' in section '{}' line {}",
                        entry.target, entry.section, entry.line
                    ),
                }
            })
            .collect()
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Paginación por cursor estable
// ─────────────────────────────────────────────────────────────────────────────

/// Una página de un listado ordenado por clave ascendente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page<T> {
    /// Elementos de esta página, en orden de clave ascendente.
    pub items: Vec<T>,
    /// Cursor para la página siguiente (última clave entregada),
    /// cuando quedan elementos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Total de elementos del conjunto completo.
    pub total: usize,
}

/// Pagina `items` (que el llamante entrega ordenados por `key`
/// ascendente) tras el cursor dado. El cursor es la clave del
/// último elemento de la página anterior: la siguiente página
/// contiene las claves estrictamente mayores, así que concatenar
/// las páginas particiona el conjunto sin solape ni huecos y el
/// recorrido es determinista. `page_size` debe estar en
/// `1..=MAX_PAGE_SIZE`.
pub fn paginate_by_key<T: Clone>(
    items: Vec<T>,
    key: impl Fn(&T) -> String,
    cursor: Option<&str>,
    page_size: usize,
) -> Result<Page<T>, DesignLensError> {
    if page_size == 0 || page_size > MAX_PAGE_SIZE {
        return Err(DesignLensError::InvalidPageSize(page_size));
    }
    let total = items.len();
    let start = match cursor {
        None => 0,
        Some(cursor) => items.partition_point(|item| key(item).as_str() <= cursor),
    };
    let end = (start + page_size).min(total);
    let page_items: Vec<T> = items[start..end].to_vec();
    let next_cursor = if end < total {
        page_items.last().map(|item| key(item))
    } else {
        None
    };
    Ok(Page {
        items: page_items,
        next_cursor,
        total,
    })
}

/// Pagina resúmenes de kits instalados por id ascendente (el orden
/// de `read_installed_kits`/`list_kits`, C09).
pub fn paginate_kit_summaries(
    kits: &[KitSummary],
    cursor: Option<&str>,
    page_size: usize,
) -> Result<Page<KitSummary>, DesignLensError> {
    let mut sorted = kits.to_vec();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    paginate_by_key(sorted, |kit| kit.id.clone(), cursor, page_size)
}

/// Pagina ids de generadores instalados (orden ascendente).
pub fn paginate_ids(
    ids: &[String],
    cursor: Option<&str>,
    page_size: usize,
) -> Result<Page<String>, DesignLensError> {
    let mut sorted = ids.to_vec();
    sorted.sort();
    sorted.dedup();
    paginate_by_key(sorted, |id| id.clone(), cursor, page_size)
}

// ─────────────────────────────────────────────────────────────────────────────
// Lentes de diseño como datos (vistas sobre registros existentes)
// ─────────────────────────────────────────────────────────────────────────────

/// Fuente de datos existente sobre la que proyecta una lente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LensSource {
    /// Índice derivado del GDD (citas con veredicto).
    Gdd,
    /// Reglas del Lab C23 (entidad por comportamiento).
    Lab,
    /// Huesos del esqueleto de un `RigStudioState` (C12/C13).
    Rig,
    /// Clips de huesos (C08) y clips sprite de escena.
    Motion,
    /// Assets declarados por los kits instalados + generadores.
    Assets,
    /// Kits instalados (registro C09).
    Kits,
    /// Biomas presentes en un mundo generado (C19).
    Biome,
    /// Locales en uso del catálogo de localización (C21).
    Locales,
}

/// Definición serializable de una lente de diseño. Declarar una
/// lente nueva es aportar estos datos; no requiere código del core.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignLensDef {
    /// Identificador estable (`"design"`, `"rig"`, …).
    pub id: String,
    /// Título legible.
    #[serde(default)]
    pub title: String,
    /// Descripción de qué proyecta.
    #[serde(default)]
    pub description: String,
    /// Fuentes existentes a proyectar, en orden de precedencia.
    #[serde(default)]
    pub sources: Vec<LensSource>,
    /// Filtro por esquema de referencia (`"asset"`, `"rule"`, …);
    /// vacío = todos. Aplica a la fuente GDD.
    #[serde(default)]
    pub schemes: Vec<String>,
    /// Subcadena sin distinción de mayúsculas sobre id/resumen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_contains: Option<String>,
}

impl DesignLensDef {
    /// Validación estructural de la definición.
    pub fn validate(&self) -> Result<(), DesignLensError> {
        if self.id.is_empty() || self.id.len() > 64 {
            return Err(DesignLensError::InvalidLens(format!(
                "lens id '{}' must be 1..=64 chars",
                self.id
            )));
        }
        if self.sources.is_empty() {
            return Err(DesignLensError::InvalidLens(format!(
                "lens '{}' declares no sources",
                self.id
            )));
        }
        Ok(())
    }
}

/// Parsea una definición de lente desde JSON (configuración pura).
pub fn parse_lens_def(bytes: &[u8]) -> Result<DesignLensDef, DesignLensError> {
    let def: DesignLensDef = serde_json::from_slice(bytes)
        .map_err(|e| DesignLensError::InvalidLens(format!("not a valid lens definition: {e}")))?;
    def.validate()?;
    Ok(def)
}

/// Las cinco lentes C26 incorporadas, como datos.
pub fn builtin_design_lenses() -> Vec<DesignLensDef> {
    let make = |id: &str, title: &str, description: &str, sources: Vec<LensSource>| DesignLensDef {
        id: id.to_string(),
        title: title.to_string(),
        description: description.to_string(),
        sources,
        schemes: Vec::new(),
        name_contains: None,
    };
    vec![
        make(
            "design",
            "Design",
            "GDD citations (with resolution verdicts) plus Lab rules",
            vec![LensSource::Gdd, LensSource::Lab],
        ),
        make(
            "rig",
            "Rig",
            "Skeleton bones of the rig under review",
            vec![LensSource::Rig],
        ),
        make(
            "motion",
            "Motion",
            "Bone clips (C08) and scene sprite clips",
            vec![LensSource::Motion],
        ),
        make(
            "assets",
            "Assets",
            "Kit-declared assets, installed kits and generators",
            vec![LensSource::Assets, LensSource::Kits],
        ),
        make(
            "biome",
            "Biome",
            "Biomes present in the generated world (C19)",
            vec![LensSource::Biome],
        ),
    ]
}

/// Una lente incorporada por id, si existe.
pub fn builtin_lens(id: &str) -> Option<DesignLensDef> {
    builtin_design_lenses().into_iter().find(|def| def.id == id)
}

/// Contexto prestado para evaluar lentes: referencias a registros
/// existentes, nunca copias propiedad de la lente.
#[derive(Debug, Clone, Copy, Default)]
pub struct DesignLensContext<'a> {
    /// Índice derivado del GDD, para la fuente `gdd`.
    pub gdd_index: Option<&'a GddIndex>,
    /// Escenario del Lab, para la fuente `lab`.
    pub lab: Option<&'a LabScenario>,
    /// Estado del Rig Studio, para `rig`/`motion`.
    pub rig: Option<&'a RigStudioState>,
    /// Clips sprite de la escena, para `motion`.
    pub scene_clips: &'a [AnimationClip],
    /// Kits instalados, para `assets`/`kits`.
    pub kits: &'a [KitManifest],
    /// Ids de generadores instalados, para `assets`.
    pub generator_ids: &'a [String],
    /// Mundo generado, para `biome`.
    pub world: Option<&'a GeneratedWorld>,
    /// Catálogo de localización, para `locales`.
    pub locales: Option<&'a LocalizationCatalog>,
}

/// Una referencia navegable producida por una lente:
/// objetivo completo (`asset:…`), esquema, id y resumen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignRef {
    /// Objetivo completo (`"asset:characters/player"`, `"bone:…"`, …).
    pub target: String,
    /// Esquema (`"asset"`, `"rule"`, `"bone"`, `"clip"`, `"biome"`, `"kit"`, `"locale"`).
    pub scheme: String,
    /// Id tras el esquema.
    pub id: String,
    /// Resumen de una línea derivado del registro de origen.
    pub summary: String,
}

/// Resultado de consultar una lente: página de refs + notas honestas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignLensResult {
    /// Id de la lente evaluada.
    pub lens_id: String,
    /// Página de referencias ordenadas por objetivo.
    pub page: Page<DesignRef>,
    /// Límites declarados: fuentes sin datos en el contexto (NOT_RUN).
    pub notes: Vec<String>,
}

fn lab_behavior_kind(behavior: &LabBehaviorSpec) -> &'static str {
    match behavior {
        LabBehaviorSpec::Player { .. } => "player",
        LabBehaviorSpec::MovingPlatform { .. } => "moving_platform",
        LabBehaviorSpec::WaypointMover { .. } => "waypoint_mover",
        LabBehaviorSpec::SeekMover { .. } => "seek_mover",
        LabBehaviorSpec::ImpactTarget { .. } => "impact_target",
        LabBehaviorSpec::ResourcePickup { .. } => "resource_pickup",
        LabBehaviorSpec::Door { .. } => "door",
        LabBehaviorSpec::Rule { .. } => "rule",
    }
}

fn name_matches(needle: &Option<String>, haystacks: &[&str]) -> bool {
    match needle {
        None => true,
        Some(needle) => {
            let needle = needle.to_lowercase();
            haystacks
                .iter()
                .any(|text| text.to_lowercase().contains(&needle))
        }
    }
}

fn design_ref(scheme: &str, id: String, summary: String) -> DesignRef {
    DesignRef {
        target: format!("{scheme}:{id}"),
        scheme: scheme.to_string(),
        id,
        summary,
    }
}

/// Evalúa una lente sobre el contexto: conjunto completo ordenado
/// por objetivo, sin paginar y sin duplicados por objetivo (la
/// primera fuente en orden de declaración gana el resumen).
/// Devuelve también las notas `NOT_RUN` de fuentes sin datos.
pub fn evaluate_lens(
    def: &DesignLensDef,
    ctx: &DesignLensContext<'_>,
) -> Result<(Vec<DesignRef>, Vec<String>), DesignLensError> {
    def.validate()?;
    let mut refs: Vec<DesignRef> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    fn push_unique(refs: &mut Vec<DesignRef>, candidate: DesignRef) {
        if !refs
            .iter()
            .any(|existing| existing.target == candidate.target)
        {
            refs.push(candidate);
        }
    }
    for source in &def.sources {
        match source {
            LensSource::Gdd => {
                let Some(index) = ctx.gdd_index else {
                    notes.push("gdd source NOT_RUN: no GDD index in context".to_string());
                    continue;
                };
                // Un ref por objetivo citado; resumen con secciones.
                let mut by_target: BTreeMap<
                    String,
                    (String, String, BTreeSet<String>, usize, bool),
                > = BTreeMap::new();
                for entry in &index.entries {
                    let scheme_name = entry.scheme.as_str();
                    if !def.schemes.is_empty() && !def.schemes.iter().any(|s| s == &scheme_name) {
                        continue;
                    }
                    let slot = by_target.entry(entry.target.clone()).or_insert_with(|| {
                        (
                            scheme_name.clone(),
                            entry.value.clone(),
                            BTreeSet::new(),
                            0,
                            entry.verdict == RefVerdict::Dangling,
                        )
                    });
                    slot.2.insert(entry.section.clone());
                    slot.3 += 1;
                }
                for (target, (scheme, id, sections, count, dangling)) in by_target {
                    let verdict = if dangling { "dangling" } else { "cited" };
                    let summary = format!(
                        "{verdict} x{count} in {}",
                        sections.into_iter().collect::<Vec<_>>().join("; ")
                    );
                    let candidate = DesignRef {
                        target,
                        scheme,
                        id,
                        summary,
                    };
                    if name_matches(&def.name_contains, &[&candidate.id, &candidate.summary]) {
                        push_unique(&mut refs, candidate);
                    }
                }
            }
            LensSource::Lab => {
                let Some(lab) = ctx.lab else {
                    notes.push("lab source NOT_RUN: no Lab scenario in context".to_string());
                    continue;
                };
                for behavior in &lab.behaviors {
                    let candidate = design_ref(
                        "rule",
                        behavior.entity().to_string(),
                        format!(
                            "lab {} in scenario '{}'",
                            lab_behavior_kind(behavior),
                            lab.name
                        ),
                    );
                    if name_matches(&def.name_contains, &[&candidate.id, &candidate.summary]) {
                        push_unique(&mut refs, candidate);
                    }
                }
            }
            LensSource::Rig => {
                // TASK-258: bones come from the canonical
                // selected definition.
                let Some(rig) = ctx.rig else {
                    notes.push("rig source NOT_RUN: no RigStudioState in context".to_string());
                    continue;
                };
                let Some((rig_def, _)) = rig.selected_pair() else {
                    notes.push(
                        "rig source NOT_RUN: no canonical rig selection in context".to_string(),
                    );
                    continue;
                };
                for bone in &rig_def.skeleton.bones {
                    let candidate = design_ref(
                        "bone",
                        bone.id.as_str().to_string(),
                        format!("{} ({:?})", bone.name, bone.role),
                    );
                    if name_matches(&def.name_contains, &[&candidate.id, &candidate.summary]) {
                        push_unique(&mut refs, candidate);
                    }
                }
            }
            LensSource::Motion => {
                let mut produced = false;
                // TASK-258: clips come from the canonical
                // selected instance.
                if let Some(rig) = ctx.rig
                    && let Some((_, rig_inst)) = rig.selected_pair()
                {
                    for clip in &rig_inst.clips {
                        produced = true;
                        let candidate = design_ref(
                            "clip",
                            clip.name.clone(),
                            format!(
                                "bone clip, {} track(s), {} ms",
                                clip.tracks.len(),
                                clip.duration_ms as u64
                            ),
                        );
                        if name_matches(&def.name_contains, &[&candidate.id, &candidate.summary]) {
                            push_unique(&mut refs, candidate);
                        }
                    }
                }
                for clip in ctx.scene_clips {
                    produced = true;
                    let candidate = design_ref(
                        "clip",
                        clip.name.clone(),
                        format!(
                            "sprite clip, {} frame(s), loop={}",
                            clip.frames.len(),
                            clip.loop_
                        ),
                    );
                    if name_matches(&def.name_contains, &[&candidate.id, &candidate.summary]) {
                        push_unique(&mut refs, candidate);
                    }
                }
                if !produced {
                    notes.push(
                        "motion source NOT_RUN: no rig clips or scene clips in context".to_string(),
                    );
                }
            }
            LensSource::Assets => {
                for kit in ctx.kits {
                    for asset in &kit.content.assets {
                        let candidate = design_ref(
                            "asset",
                            asset.logical_path.clone(),
                            format!("from kit {}", kit.id),
                        );
                        if name_matches(&def.name_contains, &[&candidate.id, &candidate.summary]) {
                            push_unique(&mut refs, candidate);
                        }
                    }
                }
                for generator_id in ctx.generator_ids {
                    let candidate = design_ref(
                        "kit",
                        generator_id.clone(),
                        "installed generator".to_string(),
                    );
                    if name_matches(&def.name_contains, &[&candidate.id, &candidate.summary]) {
                        push_unique(&mut refs, candidate);
                    }
                }
            }
            LensSource::Kits => {
                for kit in ctx.kits {
                    let candidate =
                        design_ref("kit", kit.id.clone(), format!("kit {}", kit.version));
                    if name_matches(&def.name_contains, &[&candidate.id, &candidate.summary]) {
                        push_unique(&mut refs, candidate);
                    }
                }
            }
            LensSource::Biome => {
                let Some(world) = ctx.world else {
                    notes.push("biome source NOT_RUN: no generated world in context".to_string());
                    continue;
                };
                let mut counts: BTreeMap<String, usize> = BTreeMap::new();
                for cell in world.int_grid.values.values() {
                    *counts
                        .entry(biome_identifier(cell.value).to_string())
                        .or_default() += 1;
                }
                for (identifier, count) in counts {
                    let candidate =
                        design_ref("biome", identifier, format!("{count} cell(s) in world"));
                    if name_matches(&def.name_contains, &[&candidate.id, &candidate.summary]) {
                        push_unique(&mut refs, candidate);
                    }
                }
            }
            LensSource::Locales => {
                let Some(catalog) = ctx.locales else {
                    notes.push(
                        "locales source NOT_RUN: no localization catalog in context".to_string(),
                    );
                    continue;
                };
                for locale in catalog.locales_in_use() {
                    let candidate = design_ref(
                        "locale",
                        locale.to_string(),
                        format!("locale in catalog scope {:?}", catalog.scope),
                    );
                    if name_matches(&def.name_contains, &[&candidate.id, &candidate.summary]) {
                        push_unique(&mut refs, candidate);
                    }
                }
            }
        }
    }
    refs.sort_by(|a, b| a.target.cmp(&b.target));
    Ok((refs, notes))
}

/// Consulta una lente con paginación por cursor.
pub fn query_design_lens(
    def: &DesignLensDef,
    ctx: &DesignLensContext<'_>,
    cursor: Option<&str>,
    page_size: usize,
) -> Result<DesignLensResult, DesignLensError> {
    let (refs, notes) = evaluate_lens(def, ctx)?;
    let page = paginate_by_key(
        refs,
        |candidate| candidate.target.clone(),
        cursor,
        page_size,
    )?;
    Ok(DesignLensResult {
        lens_id: def.id.clone(),
        page,
        notes,
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Composición de kits: conflictos tipados antes de instalar
// ─────────────────────────────────────────────────────────────────────────────

/// Clase de colisión entre dos kits instalables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKind {
    /// Misma ruta lógica de asset en dos kits.
    AssetPath,
    /// Misma receta no-builtin declarada por dos kits (dos
    /// publicaciones del mismo nombre). Reutilizar una receta
    /// builtin compartida no es un conflicto (TASK-597).
    RecipeName,
    /// Misma función DSL declarada por dos kits.
    FunctionName,
}

/// Un conflicto concreto entre kits, con el id en disputa y los
/// kits implicados (ordenados).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KitConflict {
    /// Clase de colisión.
    pub kind: ConflictKind,
    /// Id en disputa (ruta lógica, receta o función).
    pub id: String,
    /// Kits que declaran el id, ordenados.
    pub kits: Vec<String>,
}

/// Detecta colisiones entre kits: mismo `logical_path` de asset,
/// misma función DSL en más de un kit, o mismo nombre de receta
/// no-builtin publicado por más de un kit. Un nombre de receta
/// builtin (`BUILTIN_RECIPE_NAMES`) compartido es *consumo* de
/// la definición única de `builtin.logic-recipes`, no una doble
/// publicación: dos kits que lo reutilizan resuelven la misma
/// receta y no colisionan (TASK-597, consumo vs publicación).
/// Salida ordenada por (clase, id); vacía si no hay conflictos.
pub fn find_kit_conflicts(kits: &[KitManifest]) -> Vec<KitConflict> {
    fn collect(
        kind: ConflictKind,
        entries: impl Iterator<Item = (String, String)>,
    ) -> Vec<KitConflict> {
        let mut by_id: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (id, kit_id) in entries {
            by_id.entry(id).or_default().insert(kit_id);
        }
        by_id
            .into_iter()
            .filter(|(_, owners)| owners.len() > 1)
            .map(|(id, owners)| KitConflict {
                kind,
                id,
                kits: owners.into_iter().collect(),
            })
            .collect()
    }
    let mut conflicts = Vec::new();
    conflicts.extend(collect(
        ConflictKind::AssetPath,
        kits.iter().flat_map(|kit| {
            kit.content
                .assets
                .iter()
                .map(move |a| (a.logical_path.clone(), kit.id.clone()))
        }),
    ));
    conflicts.extend(collect(
        ConflictKind::RecipeName,
        kits.iter().flat_map(|kit| {
            kit.content
                .recipes
                .iter()
                // Consumo de una receta builtin: comparte la
                // definición única, nunca colisiona (TASK-597).
                .filter(|r| !crate::extension::BUILTIN_RECIPE_NAMES.contains(&r.as_str()))
                .map(move |r| (r.clone(), kit.id.clone()))
        }),
    ));
    conflicts.extend(collect(
        ConflictKind::FunctionName,
        kits.iter().flat_map(|kit| {
            kit.content
                .functions
                .iter()
                .map(move |f| (f.clone(), kit.id.clone()))
        }),
    ));
    conflicts.sort_by(|a, b| (a.kind, &a.id).cmp(&(b.kind, &b.id)));
    conflicts
}

/// Instala un kit con control de conflictos C26: parsea y valida,
/// detecta conflictos contra los kits ya instalados y solo si no
/// hay ninguno delega en el registro C09 ([`install_kit`]). Ante
/// conflicto no muta ni el store ni el registro.
pub fn install_kit_checked(
    store: &dyn ProjectStore,
    registry: &mut dyn ExtensionRegistryPort,
    manifest_bytes: &[u8],
) -> Result<KitSummary, ComposeError> {
    let manifest = parse_kit_manifest(manifest_bytes)?;
    manifest.validate()?;
    let mut combined = read_installed_kits(store)?;
    combined.push(manifest.clone());
    let conflicts: Vec<KitConflict> = find_kit_conflicts(&combined)
        .into_iter()
        .filter(|conflict| conflict.kits.contains(&manifest.id))
        .collect();
    if !conflicts.is_empty() {
        return Err(ComposeError::Conflicts(conflicts));
    }
    Ok(install_kit(store, registry, manifest_bytes)?)
}

// ─────────────────────────────────────────────────────────────────────────────
// Persistencia del GDD en el ProjectStore (el índice nunca se guarda como autoridad)
// ─────────────────────────────────────────────────────────────────────────────

/// Guarda el texto del GDD en el store (autoridad = el texto).
pub fn save_gdd(store: &dyn ProjectStore, text: &str) -> Result<(), DesignLensError> {
    store.write(GDD_STORE_PATH, text.as_bytes(), true)?;
    Ok(())
}

/// Carga y parsea el GDD del store; `GddNotFound` si no existe.
pub fn load_gdd(store: &dyn ProjectStore) -> Result<GddDocument, DesignLensError> {
    let bytes = store.read(GDD_STORE_PATH).map_err(|error| match error {
        StoreError::NotFound(path) => DesignLensError::GddNotFound(path),
        other => DesignLensError::Store(other),
    })?;
    let text = String::from_utf8(bytes).map_err(|e| {
        DesignLensError::InvalidLens(format!("stored GDD at {GDD_STORE_PATH} is not UTF-8: {e}"))
    })?;
    Ok(GddDocument::parse(&text))
}

/// Reconstruye el índice desde el GDD guardado + universo dado.
/// Equivalente a borrar cualquier índice previo y recalcular:
/// no existe lectura de índice persistido en ninguna ruta.
pub fn rebuild_index_from_store(
    store: &dyn ProjectStore,
    universe: &RefUniverse,
) -> Result<GddIndex, DesignLensError> {
    let doc = load_gdd(store)?;
    Ok(GddIndex::build(&doc, universe))
}

/// Referencia el GDD desde el documento de escena siguiendo el
/// patrón `extension_data` de los estudios C12/C19 (solo la ruta;
/// el índice se deriva siempre al leer).
pub fn attach_gdd_ref(doc: &mut SceneDocument) {
    doc.extension_data.insert(
        GDD_SCENE_EXTENSION_KEY.to_string(),
        serde_json::Value::String(GDD_STORE_PATH.to_string()),
    );
}
