use rust_decimal::Decimal;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Price {
    pub input: Decimal,
    pub cached_input: Decimal,
    pub output: Decimal,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Prices {
    pub currency: String,
    pub currency_symbol: String,
    pub models: BTreeMap<String, Price>,
}

impl Default for Prices {
    fn default() -> Self {
        Self {
            currency: "USD".into(),
            currency_symbol: "$".into(),
            models: BTreeMap::new(),
        }
    }
}

pub fn default_path() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    let path = exe.with_file_name("prices.json");
    if !path.exists()
        && let Some(target) = exe.parent().and_then(Path::parent)
        && target.ends_with("target")
        && let Some(project) = target.parent()
    {
        return project.join("prices.json");
    }
    path
}

pub fn amount(value: &str) -> Result<Decimal, String> {
    let amount = Decimal::from_str_exact(value.trim())
        .or_else(|_| Decimal::from_scientific(value.trim()))
        .map_err(|_| format!("无效单价「{value}」"))?;
    if amount < Decimal::ZERO {
        return Err("单价不能为负数".into());
    }
    Ok(amount)
}

pub fn check_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty()
        || name == "*"
        || name
            .strip_suffix('*')
            .unwrap_or(name)
            .contains(['*', '?', '[', ']'])
    {
        return Err("请填写模型名，通配符仅支持末尾的一个 *，例如 gpt-5-*".into());
    }
    Ok(())
}

impl Prices {
    pub fn find(&self, model: &str) -> Option<&Price> {
        self.models.get(model).or_else(|| {
            self.models
                .iter()
                .filter_map(|(name, price)| {
                    let prefix = name.strip_suffix('*')?;
                    (model.starts_with(prefix) && model.len() > prefix.len())
                        .then_some((prefix.len(), price))
                })
                .max_by_key(|(length, _)| *length)
                .map(|(_, p)| p)
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let data = fs::read_to_string(path).map_err(|e| format!("{} · {e}", path.display()))?;
        let json: Value = serde_json::from_str(data.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("价格配置 JSON 格式错误 · {e}"))?;
        let mut prices = Self::default();
        for (name, target) in [
            ("currency", &mut prices.currency),
            ("currency_symbol", &mut prices.currency_symbol),
        ] {
            if let Some(v) = json[name].as_str().map(str::trim).filter(|v| !v.is_empty()) {
                *target = v.into();
            }
        }
        for (name, v) in json["models"]
            .as_object()
            .ok_or("价格配置缺少 models 对象")?
        {
            let name = name.trim();
            check_name(name)?;
            if !v.is_object() {
                return Err(format!("模型 {name} 的价格必须是对象"));
            }
            let field = |key: &str| {
                let Some(value) = v.get(key) else {
                    return Ok(Decimal::ZERO);
                };
                let raw = value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_string);
                amount(&raw).map_err(|error| format!("{name} · {key} · {error}"))
            };
            let price = Price {
                input: field("input")?,
                cached_input: field("cached_input")?,
                output: field("output")?,
                note: v["note"].as_str().unwrap_or("").into(),
            };
            if prices.models.insert(name.into(), price).is_some() {
                return Err(format!("模型名称重复 · {name}"));
            }
        }
        Ok(prices)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        for (name, p) in &self.models {
            check_name(name)?;
            if [p.input, p.cached_input, p.output]
                .into_iter()
                .any(|v| v < Decimal::ZERO)
            {
                return Err(format!("模型 {name} 的单价不能为负数"));
            }
        }
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(&mut file, self).map_err(|e| e.to_string())?;
        writeln!(file)
            .and_then(|_| file.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        file.persist(path).map_err(|e| e.error.to_string())?;
        Ok(())
    }
}
