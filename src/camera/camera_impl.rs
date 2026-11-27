// Generated from camera_impl.rs.tera template. Edit the template, not the generated file.

//! Internal primitives for building view and projection matrices, plus
//! inverse projection, unproject, and screen-space conversion.
//!
//! Each function is parameterized over const generics that select the
//! coordinate system convention:
//!
//! * `RH` - right-handed (`true`) vs left-handed (`false`) view space
//! * `ZO` - NDC Z maps to `[0, 1]` (`true`) vs `[-1, 1]` (`false`)
//! * `YFLIP` - NDC Y points down (`true`) vs up (`false`)
//!
//! ## Shared conventions
//!
//! All projection and inverse-projection functions share the same
//! conventions so that perspective and orthographic projections are
//! consistent and verifiable:
//!
//! * **Near/far planes**: `near` and `far` are always positive distances
//!   along the view direction. In LH view space forward is +Z, in RH it is -Z.
//! * **Depth range**: controlled by `ZO`. `[-1,1]` for OpenGL, `[0,1]` for
//!   Vulkan/DirectX. Perspective and orthographic use the same mapping.
//! * **Y direction**: controlled by `YFLIP`. When true, NDC Y points down
//!   (Vulkan). Screen-space Y (viewport) is always top-left origin, Y-down.
//! * **Inverse pair**: `project(proj, v)` and `unproject(proj, ndc)` are
//!   exact inverses for all points between the near and far planes.
//!
//! These are called by the public wrappers in `lh::proj`, `rh::proj`,
//! `lh::view`, and `rh::view` and should not be used directly.

use crate::{Affine3, Affine3A, Mat3, Mat3A, Mat4, Quat, Vec2, Vec3, Vec3A, Vec4, f32::math};

/// Computes an orthonormal view basis from eye, direction, and up.
#[inline(always)]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
fn look_to_axes4<const RH: bool>(eye: Vec3, dir: Vec3, up: Vec3) -> [Vec3; 4] {
    glam_assert!(dir.is_normalized());
    glam_assert!(up.is_normalized());
    let f = if RH { dir } else { -dir };
    let s = f.cross(up).normalize();
    let u = s.cross(f);
    [
        Vec3::new(s.x, u.x, -f.x),
        Vec3::new(s.y, u.y, -f.y),
        Vec3::new(s.z, u.z, -f.z),
        Vec3::new(-eye.dot(s), -eye.dot(u), eye.dot(f)),
    ]
}

/// Same as [`look_to_axes4`] but without the translation row.
#[inline(always)]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
fn look_to_axes3<const RH: bool>(dir: Vec3, up: Vec3) -> [Vec3; 3] {
    glam_assert!(dir.is_normalized());
    glam_assert!(up.is_normalized());
    let f = if RH { dir } else { -dir };
    let s = f.cross(up).normalize();
    let u = s.cross(f);
    [
        Vec3::new(s.x, u.x, -f.x),
        Vec3::new(s.y, u.y, -f.y),
        Vec3::new(s.z, u.z, -f.z),
    ]
}

/// Assembles a `Mat4` view matrix from eye, direction, and up.
#[inline]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
pub(crate) fn look_to_mat4<const RH: bool>(eye: Vec3, dir: Vec3, up: Vec3) -> Mat4 {
    let axes = look_to_axes4::<RH>(eye, dir, up);
    Mat4::from_cols(
        axes[0].extend(0.0),
        axes[1].extend(0.0),
        axes[2].extend(0.0),
        axes[3].extend(1.0),
    )
}

/// Assembles an `Affine3` view transform from eye, direction, and up.
#[inline]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
pub(crate) fn look_to_affine3<const RH: bool>(eye: Vec3, dir: Vec3, up: Vec3) -> Affine3 {
    let axes = look_to_axes4::<RH>(eye, dir, up);
    Affine3 {
        matrix3: Mat3::from_cols(axes[0], axes[1], axes[2]),
        translation: axes[3],
    }
}

/// Assembles an `Affine3A` view transform from eye, direction, and up.
#[inline]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
pub(crate) fn look_to_affine3a<const RH: bool>(eye: Vec3, dir: Vec3, up: Vec3) -> Affine3A {
    let axes = look_to_axes4::<RH>(eye, dir, up);
    Affine3A {
        matrix3: Mat3A::from_cols(
            Vec3A::from(axes[0]),
            Vec3A::from(axes[1]),
            Vec3A::from(axes[2]),
        ),
        translation: Vec3A::from(axes[3]),
    }
}

/// Returns a `Mat3A` view rotation (no translation) from direction and up.
#[inline]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
pub(crate) fn look_to_mat3a<const RH: bool>(dir: Vec3, up: Vec3) -> Mat3A {
    let axes = look_to_axes3::<RH>(dir, up);
    Mat3A::from_cols(
        Vec3A::from(axes[0]),
        Vec3A::from(axes[1]),
        Vec3A::from(axes[2]),
    )
}

/// Returns a `Mat3` view rotation (no translation) from direction and up.
#[inline]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
pub(crate) fn look_to_mat3<const RH: bool>(dir: Vec3, up: Vec3) -> Mat3 {
    let axes = look_to_axes3::<RH>(dir, up);
    Mat3::from_cols(axes[0], axes[1], axes[2])
}

/// Returns a `Quat` representing a view rotation from direction and up.
#[inline]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
pub(crate) fn look_to_quat<const RH: bool>(dir: Vec3, up: Vec3) -> Quat {
    let axes = look_to_axes3::<RH>(dir, up);
    Quat::from_rotation_axes(axes[0], axes[1], axes[2])
}

/// Builds a perspective projection matrix from FOV, aspect, and near/far planes.
///
/// # Panics
///
/// Will panic if `vertical_fov` is not in the range `(0, π)`, if `aspect_ratio` is zero,
/// or if `near` or `far` are <= 0, or if `near` is equal to `far`, when `glam_assert` is enabled.
#[inline]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
pub(crate) fn perspective<const RH: bool, const ZO: bool, const YFLIP: bool>(
    vertical_fov: f32,
    aspect_ratio: f32,
    near: f32,
    far: f32,
) -> Mat4 {
    glam_assert!(vertical_fov > 0.0 && vertical_fov < core::f32::consts::PI);
    glam_assert!(aspect_ratio != 0.0);
    glam_assert!(near > 0.0 && far > 0.0 && near != far);
    let (sin_fov, cos_fov) = math::sin_cos(0.5 * vertical_fov);
    let h = cos_fov / sin_fov;
    let xx = h / aspect_ratio;
    let yy = if YFLIP { -h } else { h };
    let z_range_inv = 1.0 / (far - near);

    let (zz, tz, zw) = match (ZO, RH) {
        (true, false) => (far * z_range_inv, -near * far * z_range_inv, 1.0),
        (false, false) => (
            (far + near) * z_range_inv,
            -2.0 * far * near * z_range_inv,
            1.0,
        ),
        (true, true) => (-far * z_range_inv, -near * far * z_range_inv, -1.0),
        (false, true) => (
            -(far + near) * z_range_inv,
            -2.0 * far * near * z_range_inv,
            -1.0,
        ),
    };

    Mat4::from_cols(
        Vec4::new(xx, 0.0, 0.0, 0.0),
        Vec4::new(0.0, yy, 0.0, 0.0),
        Vec4::new(0.0, 0.0, zz, zw),
        Vec4::new(0.0, 0.0, tz, 0.0),
    )
}

/// Like [`perspective`] but with an infinite far plane.
///
/// Depth approaches 1 as distance -> infinity.
///
/// # Panics
///
/// Will panic if `vertical_fov` is not in the range `(0, π)`, if `aspect_ratio` is zero,
/// or if `near` is <= 0 when `glam_assert` is enabled.
#[inline]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
pub(crate) fn perspective_infinite<const RH: bool, const ZO: bool, const YFLIP: bool>(
    vertical_fov: f32,
    aspect_ratio: f32,
    near: f32,
) -> Mat4 {
    glam_assert!(vertical_fov > 0.0 && vertical_fov < core::f32::consts::PI);
    glam_assert!(aspect_ratio != 0.0);
    glam_assert!(near > 0.0);
    let (sin_fov, cos_fov) = math::sin_cos(0.5 * vertical_fov);
    let h = cos_fov / sin_fov;
    let xx = h / aspect_ratio;
    let yy = if YFLIP { -h } else { h };
    let zz = if RH { -1.0 } else { 1.0 };
    let zw = zz;
    let tz = if ZO { -near } else { -2.0 * near };
    Mat4::from_cols(
        Vec4::new(xx, 0.0, 0.0, 0.0),
        Vec4::new(0.0, yy, 0.0, 0.0),
        Vec4::new(0.0, 0.0, zz, zw),
        Vec4::new(0.0, 0.0, tz, 0.0),
    )
}

/// Infinite perspective with reversed Z: near maps to depth 1, infinity to 0.
///
/// Improves floating-point depth precision for distant objects.
///
/// # Panics
///
/// Will panic if `vertical_fov` is not in the range `(0, π)`, if `aspect_ratio` is zero,
/// or if `near` is <= 0 when `glam_assert` is enabled.
#[inline]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
pub(crate) fn perspective_infinite_reverse<const RH: bool, const YFLIP: bool>(
    vertical_fov: f32,
    aspect_ratio: f32,
    near: f32,
) -> Mat4 {
    glam_assert!(vertical_fov > 0.0 && vertical_fov < core::f32::consts::PI);
    glam_assert!(aspect_ratio != 0.0);
    glam_assert!(near > 0.0);
    let (sin_fov, cos_fov) = math::sin_cos(0.5 * vertical_fov);
    let h = cos_fov / sin_fov;
    let xx = h / aspect_ratio;
    let yy = if YFLIP { -h } else { h };
    let zw = if RH { -1.0 } else { 1.0 };
    let tz = near;
    Mat4::from_cols(
        Vec4::new(xx, 0.0, 0.0, 0.0),
        Vec4::new(0.0, yy, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 0.0, zw),
        Vec4::new(0.0, 0.0, tz, 0.0),
    )
}

/// Builds an orthographic projection from left, right, bottom, top, near, far bounds.
///
/// # Panics
///
/// Will panic if `left` is equal to `right`, if `bottom` is equal to
/// `top`, or if `near` is equal to `far` when `glam_assert` is enabled.
#[inline]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
pub(crate) fn orthographic<const RH: bool, const ZO: bool, const YFLIP: bool>(
    left: f32,
    right: f32,
    bottom: f32,
    top: f32,
    near: f32,
    far: f32,
) -> Mat4 {
    glam_assert!(left != right && bottom != top);
    glam_assert!(near != far);
    let width_inv = 1.0 / (right - left);
    let height_inv = 1.0 / (top - bottom);
    let depth_inv = 1.0 / (far - near);
    let xx = width_inv + width_inv;
    let yy = if YFLIP {
        -(height_inv + height_inv)
    } else {
        height_inv + height_inv
    };
    let (zz, tz) = match (RH, ZO) {
        (true, true) => (-depth_inv, -near * depth_inv),
        (false, true) => (depth_inv, -near * depth_inv),
        (true, false) => (-2.0 * depth_inv, -(far + near) * depth_inv),
        (false, false) => (2.0 * depth_inv, -(far + near) * depth_inv),
    };
    let tx = -(left + right) * width_inv;
    let ty = if YFLIP {
        (top + bottom) * height_inv
    } else {
        -(top + bottom) * height_inv
    };
    Mat4::from_cols(
        Vec4::new(xx, 0.0, 0.0, 0.0),
        Vec4::new(0.0, yy, 0.0, 0.0),
        Vec4::new(0.0, 0.0, zz, 0.0),
        Vec4::new(tx, ty, tz, 1.0),
    )
}

/// Builds a perspective projection from a general frustum.
///
/// # Panics
///
/// Will panic if `left` equals `right`, `bottom` equals `top`, `near` equals `far`, or
/// `near` or `far` are not positive when `glam_assert` is enabled.
#[inline]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
pub(crate) fn frustum<const RH: bool, const ZO: bool, const YFLIP: bool>(
    left: f32,
    right: f32,
    bottom: f32,
    top: f32,
    near: f32,
    far: f32,
) -> Mat4 {
    glam_assert!(left != right && bottom != top);
    glam_assert!(near > 0.0 && far > 0.0 && near != far);
    let inv_width = 1.0 / (right - left);
    let inv_height = 1.0 / (top - bottom);
    let inv_depth = 1.0 / (far - near);
    let two_near = 2.0 * near;
    let xx = two_near * inv_width;
    let yy = if YFLIP {
        -two_near * inv_height
    } else {
        two_near * inv_height
    };
    // `w` is `-z` in RH view space and `z` in LH view space, so the X and Y
    // translation terms flip with handedness too, unlike `orthographic`.
    let zx = if RH {
        (right + left) * inv_width
    } else {
        -(right + left) * inv_width
    };
    let zy = match (RH, YFLIP) {
        (true, false) | (false, true) => (top + bottom) * inv_height,
        (true, true) | (false, false) => -(top + bottom) * inv_height,
    };
    let (zz, zw, tz) = match (RH, ZO) {
        (true, true) => (-far * inv_depth, -1.0, -(far * near) * inv_depth),
        (false, true) => (far * inv_depth, 1.0, -(far * near) * inv_depth),
        (true, false) => (
            -(far + near) * inv_depth,
            -1.0,
            -(2.0 * far * near) * inv_depth,
        ),
        (false, false) => (
            (far + near) * inv_depth,
            1.0,
            -(2.0 * far * near) * inv_depth,
        ),
    };
    Mat4::from_cols(
        Vec4::new(xx, 0.0, 0.0, 0.0),
        Vec4::new(0.0, yy, 0.0, 0.0),
        Vec4::new(zx, zy, zz, zw),
        Vec4::new(0.0, 0.0, tz, 0.0),
    )
}

/// Analytical inverse of [`perspective`].
///
/// Given the same FOV, aspect, near, far parameters, this returns the matrix
/// that maps NDC coordinates back to view space.
#[inline]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
pub(crate) fn perspective_inverse<const RH: bool, const ZO: bool, const YFLIP: bool>(
    vertical_fov: f32,
    aspect_ratio: f32,
    near: f32,
    far: f32,
) -> Mat4 {
    glam_assert!(vertical_fov > 0.0 && vertical_fov < core::f32::consts::PI);
    glam_assert!(aspect_ratio != 0.0);
    glam_assert!(near > 0.0 && far > 0.0 && near != far);
    let (sin_fov, cos_fov) = math::sin_cos(0.5 * vertical_fov);
    let h = cos_fov / sin_fov;
    let inv_xx = aspect_ratio / h;
    let inv_yy = if YFLIP { -1.0 / h } else { 1.0 / h };
    let z_range = far - near;

    let (inv_zw, inv_tz, inv_zz) = match (ZO, RH) {
        (true, false) => (z_range / (near * far), 1.0 / near, 0.0),
        (false, false) => (
            z_range / (2.0 * far * near),
            (far + near) / (2.0 * far * near),
            0.0,
        ),
        (true, true) => (-z_range / (near * far), -1.0 / near, 0.0),
        (false, true) => (
            -z_range / (2.0 * far * near),
            -(far + near) / (2.0 * far * near),
            0.0,
        ),
    };

    Mat4::from_cols(
        Vec4::new(inv_xx, 0.0, 0.0, 0.0),
        Vec4::new(0.0, inv_yy, 0.0, 0.0),
        Vec4::new(0.0, 0.0, inv_zz, inv_tz),
        Vec4::new(0.0, 0.0, inv_zw, 0.0),
    )
}

/// Unproject an NDC point back to view space using perspective projection parameters.
///
/// Computes the view-space point directly without building the full inverse matrix.
#[inline]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
pub(crate) fn unproject_perspective<const RH: bool, const ZO: bool, const YFLIP: bool>(
    vertical_fov: f32,
    aspect_ratio: f32,
    near: f32,
    far: f32,
    ndc: Vec3,
) -> Vec3 {
    glam_assert!(vertical_fov > 0.0 && vertical_fov < core::f32::consts::PI);
    glam_assert!(aspect_ratio != 0.0);
    glam_assert!(near > 0.0 && far > 0.0 && near != far);
    let (sin_fov, cos_fov) = math::sin_cos(0.5 * vertical_fov);
    let h = cos_fov / sin_fov;
    let inv_xx = aspect_ratio / h;
    let inv_yy = if YFLIP { -1.0 / h } else { 1.0 / h };
    let z_range_inv = 1.0 / (far - near);

    let (zz, tz, zw) = match (ZO, RH) {
        (true, false) => (far * z_range_inv, -near * far * z_range_inv, 1.0),
        (false, false) => (
            (far + near) * z_range_inv,
            -2.0 * far * near * z_range_inv,
            1.0,
        ),
        (true, true) => (-far * z_range_inv, -near * far * z_range_inv, -1.0),
        (false, true) => (
            -(far + near) * z_range_inv,
            -2.0 * far * near * z_range_inv,
            -1.0,
        ),
    };

    let denom = zw * ndc.z - zz;
    let z_v = tz / denom;
    let x_v = ndc.x * zw * z_v * inv_xx;
    let y_v = ndc.y * zw * z_v * inv_yy;
    Vec3::new(x_v, y_v, z_v)
}

/// Analytical inverse of [`orthographic`].
#[inline]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
pub(crate) fn orthographic_inverse<const RH: bool, const ZO: bool, const YFLIP: bool>(
    left: f32,
    right: f32,
    bottom: f32,
    top: f32,
    near: f32,
    far: f32,
) -> Mat4 {
    glam_assert!(left != right && bottom != top);
    glam_assert!(near != far);
    let width_half = 0.5 * (right - left);
    let height_half = 0.5 * (top - bottom);
    let depth_range = far - near;
    let inv_xx = width_half;
    let inv_yy = if YFLIP { -height_half } else { height_half };
    let (inv_zz, inv_tz) = match (RH, ZO) {
        (true, true) => (-depth_range, -near),
        (false, true) => (depth_range, near),
        (true, false) => (-0.5 * depth_range, -0.5 * (far + near)),
        (false, false) => (0.5 * depth_range, 0.5 * (far + near)),
    };
    let inv_tx = 0.5 * (left + right);
    let inv_ty = if YFLIP {
        0.5 * (top + bottom)
    } else {
        -0.5 * (top + bottom)
    };

    Mat4::from_cols(
        Vec4::new(inv_xx, 0.0, 0.0, 0.0),
        Vec4::new(0.0, inv_yy, 0.0, 0.0),
        Vec4::new(0.0, 0.0, inv_zz, 0.0),
        Vec4::new(inv_tx, inv_ty, inv_tz, 1.0),
    )
}

/// Unproject an NDC point back to view space using orthographic projection parameters.
#[inline]
#[must_use]
#[cfg_attr(any(debug_assertions, feature = "glam-assert"), track_caller)]
pub(crate) fn unproject_orthographic<const RH: bool, const ZO: bool, const YFLIP: bool>(
    left: f32,
    right: f32,
    bottom: f32,
    top: f32,
    near: f32,
    far: f32,
    ndc: Vec3,
) -> Vec3 {
    glam_assert!(left != right && bottom != top);
    glam_assert!(near != far);
    let width_inv = 1.0 / (right - left);
    let height_inv = 1.0 / (top - bottom);
    let depth_inv = 1.0 / (far - near);
    let xx = width_inv + width_inv;
    let yy = if YFLIP {
        -(height_inv + height_inv)
    } else {
        height_inv + height_inv
    };
    let (zz, tz) = match (RH, ZO) {
        (true, true) => (-depth_inv, -near * depth_inv),
        (false, true) => (depth_inv, -near * depth_inv),
        (true, false) => (-2.0 * depth_inv, -(far + near) * depth_inv),
        (false, false) => (2.0 * depth_inv, -(far + near) * depth_inv),
    };
    let tx = -(left + right) * width_inv;
    let ty = if YFLIP {
        (top + bottom) * height_inv
    } else {
        -(top + bottom) * height_inv
    };
    let x_v = (ndc.x - tx) / xx;
    let y_v = (ndc.y - ty) / yy;
    let z_v = (ndc.z - tz) / zz;
    Vec3::new(x_v, y_v, z_v)
}

/// Convert an NDC point to viewport (pixel) coordinates.
///
/// The viewport origin is the top-left corner with Y pointing down.
/// `viewport_pos` is the top-left corner in pixels; `viewport_size` is
/// `(width, height)` in pixels.
///
/// When `y_flip` is true the input NDC Y is treated as Y-down (Vulkan);
/// when false it is Y-up (OpenGL/DirectX). In both cases the output is
/// screen Y-down.
#[inline]
#[must_use]
pub(crate) fn ndc_to_viewport(
    ndc: Vec3,
    viewport_pos: Vec2,
    viewport_size: Vec2,
    y_flip: bool,
) -> Vec3 {
    let half_width = 0.5 * viewport_size.x;
    let half_height = 0.5 * viewport_size.y;
    let screen_x = viewport_pos.x + half_width * (ndc.x + 1.0);
    let screen_y = if y_flip {
        viewport_pos.y + half_height * (ndc.y + 1.0)
    } else {
        viewport_pos.y + half_height * (1.0 - ndc.y)
    };
    Vec3::new(screen_x, screen_y, ndc.z)
}

/// Convert viewport (pixel) coordinates back to NDC.
///
/// Inverse of [`ndc_to_viewport`]. The viewport origin is top-left, Y-down.
#[inline]
#[must_use]
pub(crate) fn viewport_to_ndc(
    screen: Vec3,
    viewport_pos: Vec2,
    viewport_size: Vec2,
    y_flip: bool,
) -> Vec3 {
    let half_width = 0.5 * viewport_size.x;
    let half_height = 0.5 * viewport_size.y;
    let ndc_x = (screen.x - viewport_pos.x) / half_width - 1.0;
    let ndc_y = if y_flip {
        (screen.y - viewport_pos.y) / half_height - 1.0
    } else {
        1.0 - (screen.y - viewport_pos.y) / half_height
    };
    Vec3::new(ndc_x, ndc_y, screen.z)
}
