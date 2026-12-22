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
