// SPDX-License-Identifier: MPL-2.0
//! What the shaders of the clouds and the fog get to know, laid out as they want it.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, UVec4, Vec4};

use super::layers::MOST_LAYERS;

/// `CloudLayer` in clouds.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(super) struct LayerData {
    pub heights: Vec4,
    pub shape: Vec4,
    pub profile: Vec4,
    pub place: Vec4,
    pub more: Vec4,
}

/// `AirData` in clouds.wgsl. Zeros mean that there is nothing.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(super) struct AirData {
    pub camera: Vec4,
    pub wind: Vec4,
    pub shade_place: Vec4,
    pub shade: Vec4,
    pub fog: Vec4,
    pub fog_more: Vec4,
    pub fog_place: Vec4,
    pub layers: [LayerData; MOST_LAYERS],
    pub fog_view: Mat4,
    pub fog_since: Vec4,
    pub clouds_view: Mat4,
    pub clouds_since: Vec4,
}

/// `Task` in medium.wgsl: what one of the programs has to do.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub(super) struct Task {
    pub air: AirData,
    pub rays: Mat4,
    pub last: Mat4,
    pub hidden: Mat4,
    pub size: UVec4,
    pub part: UVec4,
    pub quality: Vec4,
    pub share: Vec4,
    pub dark: [Vec4; 2],
    pub indoors: [UVec4; 32],
    pub snow_place: Vec4,
    pub snow_more: Vec4,
    pub snow_clear: Mat4,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shaders::parsed;
    use std::mem::offset_of;

    #[test]
    fn the_layouts_are_those_of_the_shaders() {
        let module = parsed(&super::super::kernels::INJECT, true);
        let layout = |wanted: &str| {
            let (_, ty) = module
                .types
                .iter()
                .find(|(_, ty)| ty.name.as_deref() == Some(wanted))
                .expect("the structure is there");
            let naga::TypeInner::Struct { members, span } = &ty.inner else {
                panic!("{wanted} is no structure")
            };
            let offsets: Vec<usize> = members.iter().map(|member| member.offset as usize).collect();
            (offsets, *span as usize)
        };
        macro_rules! same {
            ($name:literal, $ty:ident, $($field:ident)*) => {
                assert_eq!(layout($name), (vec![$(offset_of!($ty, $field)),*], size_of::<$ty>()));
            };
        }
        same!("CloudLayer", LayerData, heights shape profile place more);
        same!("AirData", AirData, camera wind shade_place shade fog fog_more fog_place layers
            fog_view fog_since clouds_view clouds_since);
        same!("Task", Task, air rays last hidden size part quality share dark indoors
            snow_place snow_more snow_clear);
    }
}
