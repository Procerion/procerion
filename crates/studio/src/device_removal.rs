//! Remove a device and remap index-based source identities atomically.
use super::*;
impl Studio {
    pub(super) fn remove_device(&mut self, id: u64) {
        let Some(device) = self.instances.iter().find(|device| device.id == id) else {
            return;
        };
        if device.runtime.busy() {
            return;
        }
        if self.active_device == Some(id) {
            self.select_device(None);
        }
        self.instances.retain(|device| device.id != id);
        let mut indices = Vec::with_capacity(self.objects.len());
        let mut next = 0;
        for object in &self.objects {
            indices.push(if object.owner == Some(id) {
                None
            } else {
                let index = next;
                next += 1;
                Some(index)
            });
        }
        let remap = |tab| match tab {
            Tab::Object(index) => indices.get(index).copied().flatten().map(Tab::Object),
            tab => Some(tab),
        };
        self.active = remap(self.active).unwrap_or(Tab::Main);
        self.tabs = self.tabs.iter().copied().filter_map(remap).collect();
        if !self.tabs.contains(&self.active) {
            self.tabs.push(self.active);
        }
        self.objects.retain(|object| object.owner != Some(id));
        // All analysis and build locations contain old vector indices.
        self.project_fbs = user_fb::Catalog::default();
        self.semantic_entry = None;
        self.semantic = semantic::Client::default();
        self.task_semantic = semantic::Client::default();
        self.device_semantic = semantic::Client::default();
        self.task_semantic_owner = None;
        self.device_semantic_owner = None;
        self.semantic_info = None;
        self.rename = None;
        self.object_dialog = None;
        self.symbol_search = symbol_search::Search::default();
        self.task_navigation = task_view::Navigation::default();
        self.task_auto_check = semantic::AutoCheck::default();
        self.task_picker_open = false;
        self.object_picker = objects::Picker::default();
        self.runtime.invalidate_build_locations();
        for device in &mut self.instances {
            device.runtime.invalidate_build_locations();
        }
    }
}
