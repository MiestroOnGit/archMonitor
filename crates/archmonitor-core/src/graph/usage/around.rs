use archmonitor_plugin_api::FunctionDeclaration;

/// The declarations around a place, while the places of a file go by in order.
pub(super) struct Around<'a> {
    declarations: &'a [FunctionDeclaration],
    waiting: std::iter::Peekable<std::slice::Iter<'a, usize>>,
    pub(super) open: Vec<usize>,
}

impl<'a> Around<'a> {
    /// `declared` are the declarations of the file, by where they start.
    pub(super) fn new(declarations: &'a [FunctionDeclaration], declared: &'a [usize]) -> Self {
        Self {
            declarations,
            waiting: declared.iter().peekable(),
            open: Vec::new(),
        }
    }

    pub(super) fn move_to(&mut self, at: usize) {
        let declarations = self.declarations;
        let starts = |index: &&usize| declarations[**index].range.start <= at;
        while let Some(index) = self.waiting.next_if(starts) {
            self.open.push(*index);
        }
        self.open
            .retain(|index| declarations[*index].range.end > at);
    }
}
