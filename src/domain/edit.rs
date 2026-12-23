//! Plan de edición: tramos del vídeo que se eliminan al exportar.

/// Tramo que se quita del vídeo final.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub start: f64,
    pub end: f64,
}

impl Cut {
    pub fn length(self) -> f64 {
        (self.end - self.start).max(0.0)
    }

    pub fn contains(self, seconds: f64) -> bool {
        seconds >= self.start && seconds < self.end
    }
}

/// Ordena y fusiona los cortes solapados o contiguos.
pub fn normalize(cuts: &[Cut]) -> Vec<Cut> {
    let mut ordered: Vec<Cut> = cuts
        .iter()
        .copied()
        .filter(|cut| cut.length() > 0.001)
        .collect();
    ordered.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut merged: Vec<Cut> = Vec::new();
    for cut in ordered {
        match merged.last_mut() {
            Some(last) if cut.start <= last.end + 0.001 => {
                last.end = last.end.max(cut.end);
            }
            _ => merged.push(cut),
        }
    }
    merged
}

/// Duración total eliminada.
pub fn total_length(cuts: &[Cut]) -> f64 {
    normalize(cuts).iter().map(|cut| cut.length()).sum()
}

/// Tiempo en el vídeo de salida para un instante del original, o `None` si
/// ese instante queda dentro de un corte.
pub fn mapped_time(seconds: f64, cuts: &[Cut]) -> Option<f64> {
    let mut removed = 0.0;
    for cut in cuts {
        if cut.contains(seconds) {
            return None;
        }
        if seconds >= cut.end {
            removed += cut.length();
        }
    }
    Some((seconds - removed).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normaliza_y_fusiona() {
        let cuts = [
            Cut {
                start: 5.0,
                end: 8.0,
            },
            Cut {
                start: 1.0,
                end: 2.0,
            },
            Cut {
                start: 7.0,
                end: 9.0,
            },
        ];
        let merged = normalize(&cuts);
        assert_eq!(
            merged,
            vec![
                Cut {
                    start: 1.0,
                    end: 2.0
                },
                Cut {
                    start: 5.0,
                    end: 9.0
                }
            ]
        );
        assert!((total_length(&cuts) - 5.0).abs() < 0.001);
    }

    #[test]
    fn proyecto_ida_y_vuelta() {
        let project = Project {
            trim_start: 0.5,
            trim_end: 9.0,
            cuts: vec![Cut {
                start: 2.0,
                end: 3.0,
            }],
            strokes: vec![TimedStroke {
                stroke: super::super::annotation::Stroke {
                    tool: super::super::annotation::AnnotationTool::Arrow,
                    color: [255, 0, 0],
                    width: 0.004,
                    points: vec![(0.1, 0.2), (0.3, 0.4)],
                    text: None,
                },
                start: 1.0,
                end: 4.0,
            }],
        };
        let loaded = Project::from_json(&project.to_json()).expect("proyecto");
        assert_eq!(loaded.trim_start, 0.5);
        assert_eq!(loaded.trim_end, 9.0);
        assert_eq!(loaded.cuts.len(), 1);
        assert_eq!(loaded.cuts[0].length(), 1.0);
        assert_eq!(loaded.strokes.len(), 1);
        assert_eq!(loaded.strokes[0].start, 1.0);
        assert_eq!(
            loaded.strokes[0].stroke.tool,
            super::super::annotation::AnnotationTool::Arrow
        );
        assert_eq!(loaded.strokes[0].stroke.points.len(), 2);
    }

    #[test]
    fn mapea_tiempos_al_exportar() {
        let cuts = normalize(&[
            Cut {
                start: 2.0,
                end: 4.0,
            },
            Cut {
                start: 6.0,
                end: 7.0,
            },
        ]);
        assert_eq!(mapped_time(1.0, &cuts), Some(1.0));
        assert_eq!(mapped_time(2.5, &cuts), None);
        assert_eq!(mapped_time(4.0, &cuts), Some(2.0));
        assert_eq!(mapped_time(6.5, &cuts), None);
        assert_eq!(mapped_time(8.0, &cuts), Some(5.0));
    }
}

/// Trazo colocado en la línea de tiempo.
#[derive(Clone, Debug)]
pub struct TimedStroke {
    pub stroke: super::annotation::Stroke,
    pub start: f64,
    pub end: f64,
}

/// Proyecto de edición guardable: recorte, cortes y trazos.
#[derive(Clone, Debug, Default)]
pub struct Project {
    pub trim_start: f64,
    pub trim_end: f64,
    pub cuts: Vec<Cut>,
    pub strokes: Vec<TimedStroke>,
}

impl Project {
    pub fn to_json(&self) -> String {
        let strokes: Vec<serde_json::Value> = self
            .strokes
            .iter()
            .map(|timed| {
                serde_json::json!({
                    "inicio": timed.start,
                    "fin": timed.end,
                    "herramienta": timed.stroke.tool.id(),
                    "color": timed.stroke.color,
                    "grosor": timed.stroke.width,
                    "puntos": timed.stroke.points,
                    "texto": timed.stroke.text,
                })
            })
            .collect();
        let cuts: Vec<[f64; 2]> = self.cuts.iter().map(|cut| [cut.start, cut.end]).collect();
        serde_json::json!({
            "version": 1,
            "recorte": [self.trim_start, self.trim_end],
            "cortes": cuts,
            "trazos": strokes,
        })
        .to_string()
    }

    pub fn from_json(text: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(text).ok()?;
        let mut project = Self::default();
        if let Some(trim) = value.get("recorte").and_then(|value| value.as_array())
            && trim.len() == 2
        {
            project.trim_start = trim[0].as_f64().unwrap_or(0.0);
            project.trim_end = trim[1].as_f64().unwrap_or(0.0);
        }
        if let Some(cuts) = value.get("cortes").and_then(|value| value.as_array()) {
            project.cuts = cuts
                .iter()
                .filter_map(|cut| {
                    let pair = cut.as_array()?;
                    Some(Cut {
                        start: pair.first()?.as_f64()?,
                        end: pair.get(1)?.as_f64()?,
                    })
                })
                .collect();
        }
        if let Some(strokes) = value.get("trazos").and_then(|value| value.as_array()) {
            project.strokes = strokes
                .iter()
                .filter_map(|item| {
                    let points = item
                        .get("puntos")?
                        .as_array()?
                        .iter()
                        .filter_map(|point| {
                            let pair = point.as_array()?;
                            Some((
                                pair.first()?.as_f64()? as f32,
                                pair.get(1)?.as_f64()? as f32,
                            ))
                        })
                        .collect::<Vec<_>>();
                    let color = item.get("color")?.as_array()?;
                    Some(TimedStroke {
                        stroke: super::annotation::Stroke {
                            tool: super::annotation::AnnotationTool::from_id(
                                item.get("herramienta")?.as_str()?,
                            )?,
                            color: [
                                color.first()?.as_u64()? as u8,
                                color.get(1)?.as_u64()? as u8,
                                color.get(2)?.as_u64()? as u8,
                            ],
                            width: item.get("grosor")?.as_f64()? as f32,
                            points,
                            text: item
                                .get("texto")
                                .and_then(|value| value.as_str())
                                .map(str::to_owned),
                        },
                        start: item.get("inicio")?.as_f64()?,
                        end: item.get("fin")?.as_f64()?,
                    })
                })
                .collect();
        }
        Some(project)
    }
}
