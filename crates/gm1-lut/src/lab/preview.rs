use super::{Frame, History, Lab, Rows};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    Live,
    Enhanced,
    #[default]
    Proof,
}

impl Quality {
    pub fn next(self) -> Self {
        match self {
            Self::Proof => Self::Live,
            Self::Live => Self::Enhanced,
            Self::Enhanced => Self::Proof,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Proof => "PROOF",
            Self::Live => "LIVE",
            Self::Enhanced => "ENHANCED",
        }
    }
}
#[repr(C)]
struct Preview {
    rows: Rows,
    image: [u8; 180 * 120 * 3],
}

impl Lab {
    /// Bound the spatial lab pass to 180×120. Sampling units preserve shared chroma.
    pub fn enhanced(
        self,
        data: &mut [u8],
        size: (usize, usize),
        packed: bool,
        frame: Frame,
        history: &mut History,
    ) -> bool {
        let (w, h) = size;
        if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || (packed && !w.is_multiple_of(2))
        {
            return false;
        }
        let (unit, bytes) = if packed { (2, 4) } else { (1, 3) };
        let cols = w / unit;
        let (cw, ch) = (cols.min(180 / unit), h.min(120));
        if data.len() < cols * h * bytes {
            return false;
        }
        if (cols, h) == (cw, ch) {
            return self.process(data, size, packed, frame, Some(history));
        }
        let Some(mut lease) = crate::scratch::Lease::acquire() else {
            return false;
        };
        // SAFETY: the packed image and rows are padding-free integer storage.
        let tmp = unsafe { lease.view::<Preview>() };
        let small = &mut tmp.image[..cw * ch * bytes];
        for (i, p) in small.chunks_exact_mut(bytes).enumerate() {
            let j = ((i / cw * h / ch) * cols + i % cw * cols / cw) * bytes;
            p.copy_from_slice(&data[j..j + bytes]);
        }
        if !self.render(
            small,
            (cw * unit, ch),
            packed,
            frame,
            Some(history),
            &mut tmp.rows,
        ) {
            return false;
        }
        for (i, p) in data[..cols * h * bytes].chunks_exact_mut(bytes).enumerate() {
            let j = ((i / cols * ch / h) * cw + i % cols * cw / cols) * bytes;
            p.copy_from_slice(&small[j..j + bytes]);
        }
        true
    }
}
