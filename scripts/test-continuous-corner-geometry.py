#!/usr/bin/env python3
"""Deterministic geometry regression for the shared GPUI continuous corners.
The independent CPU reference checks the shader's fourth-order contour and
shadow cross-section formula; it does not claim native GPU visual acceptance.
"""
import math
import unittest


def smoothing(radius, half_size):
    if radius <= 0:
        return 0.0
    t = min(1., max(0., (min(half_size) - radius) / max(.25 * radius, .001)))
    return t * t * (3 - 2 * t)


def effective(radius, half_size, smooth):
    return radius + min(radius * .65, max(0., min(half_size) - radius) * .75) * smooth


def contour(x, y, radius, smooth):
    u, v = x / radius, y / radius
    return (1 - smooth) * (u * u + v * v) + smooth * (u**4 + v**4) - 1.


def shadow_extent(delta, radius, smooth):
    if radius <= 0 or smooth <= 0:
        return math.sqrt(max(0., radius * radius - delta * delta))
    y = min(1., abs(delta) / radius)
    y2 = y * y
    inside = max(0., 1. - ((1 - smooth) * y2 + smooth * y2 * y2))
    a = 1. - smooth
    x2 = 2. * inside / max(a + math.sqrt(a * a + 4. * smooth * inside), .0001)
    return radius * math.sqrt(max(0., x2))


class ContinuousCorners(unittest.TestCase):
    def test_true_circles_capsules_and_square_edges_remain_exact(self):
        for width, height, radius in [(32., 32., 16.), (150., 32., 16.), (300., 80., 40.)]:
            half = (width / 2, height / 2)
            t = smoothing(radius, half)
            self.assertEqual(t, 0.)
            self.assertEqual(effective(radius, half, t), radius)
            self.assertAlmostEqual(shadow_extent(radius * .5, radius, t), radius * math.sqrt(.75))
        self.assertEqual(smoothing(0., (100., 100.)), 0.)
        self.assertEqual(effective(0., (100., 100.), 0.), 0.)

    def test_each_transition_stays_in_its_quadrant(self):
        for width, height in [(32., 32.), (200., 60.), (512., 512.), (2560., 1600.)]:
            half = (width/2, height/2)
            for n in range(101):
                radius = min(half) * n / 100
                t = smoothing(radius, half)
                e = effective(radius, half, t)
                self.assertGreaterEqual(e, radius)
                self.assertLessEqual(e, min(half) + 1e-9)
                self.assertTrue(0 <= t <= 1)

    def test_shadow_integral_and_mask_share_the_same_zero_contour(self):
        for t in [0., .1, .5, .9, 1.]:
            for radius in [3., 14., 50.]:
                for n in range(100):
                    y = radius * n / 100
                    x = shadow_extent(y, radius, t)
                    self.assertAlmostEqual(contour(x, y, radius, t), 0., places=8)

    def test_restored_window_radius_is_more_visible_and_dpi_scaled(self):
        # The 24-DIP single contour replaces the former 14-DIP content mask
        # nested inside the separate native DWM border. Compare the logical
        # cutout on the diagonal and its device-pixel scale.
        for scale in [1.0, 1.25, 1.5, 2.0]:
            half = (800 * scale / 2, 600 * scale / 2)
            old, new = 14 * scale, 24 * scale
            old_extent = effective(old, half, smoothing(old, half))
            extent = effective(new, half, smoothing(new, half))
            cutout = extent * (1 - 2**(-.25))
            self.assertGreater(cutout, old_extent * (1 - 2**(-.25)))
            self.assertAlmostEqual(cutout / scale, 24 * 1.65 * (1 - 2**(-.25)))
            # The new curve lies wholly within the framebuffer, and its
            # diagonal join is exactly the fourth-order zero contour.
            self.assertLess(extent, min(half))
            self.assertAlmostEqual(contour(extent-cutout, extent-cutout, extent, 1.), 0.)

    def test_quartic_has_zero_curvature_at_join(self):
        r = 20.
        # At the tangency, halving v causes a ~16-fold decrease in inset
        # rather than the 4-fold ratio of an ordinary circular arc.
        a = r - shadow_extent(r * .08, r, 1.)
        b = r - shadow_extent(r * .04, r, 1.)
        self.assertAlmostEqual(a / b, 16., delta=.02)
        a = r - shadow_extent(r * .08, r, 0.)
        b = r - shadow_extent(r * .04, r, 0.)
        self.assertAlmostEqual(a / b, 4., delta=.02)


if __name__ == '__main__':
    unittest.main()
