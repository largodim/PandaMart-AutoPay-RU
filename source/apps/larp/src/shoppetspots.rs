// [x, y, floor z, heading in degrees]. The perch lifts the macaw above floor level.
pub(super) const SPOTS: [super::Post; 45] = [
    // Leonida Keys Trailer, cleared floor by the stereo and beside the bed.
    super::pet(0x3bbf_01dd, super::CAT, [-2683.89, -6050.81, 3.06, 247.00]),
    super::pet(0x3bbf_01dd, super::DOG, [-2678.47, -6052.13, 3.06, 90.00]),
    // Port Gellhorn Motel Room, either side of the foot of the bed.
    super::pet(0x16aa_abe0, super::CAT, [-5368.95, 3485.72, 65.80, 35.00]),
    super::pet(0x16aa_abe0, super::DOG, [-5368.90, 3488.07, 65.80, 153.00]),
    // Port Gellhorn Motel Suite, same layout.
    super::pet(0x85e7_36e9, super::CAT, [-5363.69, 3476.26, 65.80, 35.00]),
    super::pet(0x85e7_36e9, super::DOG, [-5363.64, 3478.61, 65.80, 153.00]),
    // Gellhorn Motor Lodge, same layout.
    super::pet(0x504d_4803, super::CAT, [-5356.33, 3462.94, 65.80, 35.00]),
    super::pet(0x504d_4803, super::DOG, [-5356.28, 3465.29, 65.80, 153.00]),
    // Key Lento House, east wall and foot of bed.
    super::pet(0x2bfc_1c7d, super::CAT, [-2343.96, -5571.82, 3.44, 54.00]),
    super::pet(0x2bfc_1c7d, super::DOG, [-2352.07, -5563.60, 3.44, 184.00]),
    // Watson Bay House, flanking the landing.
    super::pet(0x398a_64a7, super::CAT, [-4582.36, -2930.76, 5.23, 230.00]),
    super::pet(0x398a_64a7, super::DOG, [-4579.04, -2932.89, 5.23, 45.00]),
    // Bayside Apartment, living room by entry.
    super::pet(0x242f_09fb, super::CAT, [-475.74, 1234.33, 7.09, 210.00]),
    super::pet(0x242f_09fb, super::DOG, [-474.14, 1232.00, 7.09, 42.00]),
    // RASPUTIN's vacation home, lounge outside the garage.
    super::pet(0x504d_4801, super::CAT, [-1445.35, 2994.78, 14.24, 250.00]),
    super::pet(0x504d_4801, super::DOG, [-1442.95, 2992.50, 14.24, 100.00]),
    // East Grace House, entry and far side of workout area.
    super::pet(0x504d_4802, super::CAT, [-1417.39, 2990.95, 13.84, 75.00]),
    super::pet(0x504d_4802, super::DOG, [-1419.53, 2994.22, 13.84, 179.00]),
    // Little Cuba Upstairs, living room edges.
    super::pet(0x504d_4806, super::CAT, [-1138.46, 205.78, 5.41, 95.00]),
    super::pet(0x504d_4806, super::DOG, [-1142.18, 206.89, 5.41, 268.00]),
    // Larger floor positions have no separate fixture upgrade.
    super::pet(0x504d_4805, super::LARGE, [-7444.38, 670.78, 2.67, 270.0]),
    super::pet(0x5c9c_70e7, super::LARGE, [1361.40, 1381.60, 11.34, 184.0]),
    super::pet(0x01c6_75fb, super::LARGE, [-10.20, -929.90, 183.37, 148.0]),
    super::pet(0xcb30_8c9e, super::LARGE, [-2323.60, -5523.04, 5.64, 270.0]),
    super::pet(0x504d_4804, super::LARGE, [-1022.26, -1006.40, 35.51, 23.0]),
    // Vice Seven Condo, lounge with perch between palm and lamp.
    super::pet(0x5c9c_70e7, super::CAT, [1360.20, 1385.22, 11.34, 245.00]),
    super::pet(0x5c9c_70e7, super::DOG, [1359.75, 1382.53, 11.34, 304.00]),
    super::pet(0x5c9c_70e7, super::MACAW, [1363.97, 1384.10, 11.34, 110.00]),
    super::pet(0x5c9c_70e7, super::IGUANA, [1363.34, 1385.11, 11.34, 130.00]),
    // Pegassi Penthouse, dog by arrival and exotics east of bed.
    super::pet(0x01c6_75fb, super::CAT, [-7.34, -927.28, 183.37, 158.00]),
    super::pet(0x01c6_75fb, super::DOG, [-8.10, -966.55, 183.38, 270.00]),
    super::pet(0x01c6_75fb, super::MACAW, [-6.30, -928.70, 183.37, 105.00]),
    super::pet(0x01c6_75fb, super::IGUANA, [-5.46, -927.43, 183.37, 132.00]),
    // Key Lento Beach House, perch at the red sofa end.
    super::pet(0xcb30_8c9e, super::CAT, [-2325.17, -5521.85, 5.64, 272.00]),
    super::pet(0xcb30_8c9e, super::DOG, [-2322.37, -5524.36, 5.64, 298.00]),
    super::pet(0xcb30_8c9e, super::MACAW, [-2322.72, -5521.55, 5.64, 195.00]),
    super::pet(0xcb30_8c9e, super::IGUANA, [-2320.02, -5524.26, 5.64, 64.00]),
    // Star Point House, flanking the entrance hall.
    super::pet(0x504d_4805, super::CAT, [-7438.76, 669.81, 2.67, 210.00]),
    super::pet(0x504d_4805, super::DOG, [-7440.32, 670.34, 2.67, 240.00]),
    super::pet(0x504d_4805, super::MACAW, [-7439.32, 668.42, 2.67, 310.00]),
    // Keep the tail clear of the front door and the player spawning just inside.
    super::pet(0x504d_4805, super::IGUANA, [-7442.25, 670.34, 2.67, 72.00]),
    // Vice Seven Sky Loft, perch between table and wardrobe.
    super::pet(0x504d_4804, super::CAT, [-1021.69, -1003.38, 35.51, 170.00]),
    super::pet(0x504d_4804, super::DOG, [-1024.67, -1007.77, 35.51, 305.00]),
    super::pet(0x504d_4804, super::MACAW, [-1020.60, -1004.35, 35.51, 115.00]),
    super::pet(0x504d_4804, super::IGUANA, [-1024.66, -1004.38, 35.51, 185.00]),
];
