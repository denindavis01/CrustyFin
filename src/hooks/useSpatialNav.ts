import { useEffect, useState } from 'react';

/**
 * Hook for gamepad / controller connectivity and optional spatial navigation.
 * Standard keyboard scrolling and tab navigation are preserved for desktop use.
 */
export function useSpatialNav(
  _activeNavId: string,
  _setActiveNavId: React.Dispatch<React.SetStateAction<string>>
) {
  const [controllerConnected, setControllerConnected] = useState(false);
  const [controllerName, setControllerName] = useState<string | null>(null);

  // Gamepad polling loop for 10-foot TV navigation
  useEffect(() => {
    let animationFrameId: number;
    let lastButtonPress = 0;

    const handleGamepadConnected = (e: GamepadEvent) => {
      setControllerConnected(true);
      setControllerName(e.gamepad.id);
    };

    const handleGamepadDisconnected = () => {
      setControllerConnected(false);
      setControllerName(null);
    };

    window.addEventListener('gamepadconnected', handleGamepadConnected);
    window.addEventListener('gamepaddisconnected', handleGamepadDisconnected);

    const pollGamepads = () => {
      const gamepads = navigator.getGamepads ? navigator.getGamepads() : [];
      const gp = gamepads[0];
      const now = performance.now();

      if (gp && now - lastButtonPress > 180) {
        // D-Pad or Left Stick
        const dpadUp = gp.buttons[12]?.pressed || gp.axes[1] < -0.5;
        const dpadDown = gp.buttons[13]?.pressed || gp.axes[1] > 0.5;
        const dpadLeft = gp.buttons[14]?.pressed || gp.axes[0] < -0.5;
        const dpadRight = gp.buttons[15]?.pressed || gp.axes[0] > 0.5;

        if (dpadRight || dpadLeft || dpadDown || dpadUp) {
          lastButtonPress = now;
        }
      }

      animationFrameId = requestAnimationFrame(pollGamepads);
    };

    animationFrameId = requestAnimationFrame(pollGamepads);

    return () => {
      window.removeEventListener('gamepadconnected', handleGamepadConnected);
      window.removeEventListener('gamepaddisconnected', handleGamepadDisconnected);
      cancelAnimationFrame(animationFrameId);
    };
  }, []);

  return { controllerConnected, controllerName };
}
